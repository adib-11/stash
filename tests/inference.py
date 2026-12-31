"""Offline POSIX benchmark. Pass a directory containing bge.gguf and qwen.gguf."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, contextmanager
from http.client import HTTPConnection
import json
from pathlib import Path
import socket
from statistics import median
import subprocess as sp
import sys
import tempfile
from threading import Event, Thread
from time import monotonic, sleep


class Local(HTTPConnection):
    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.settimeout(120)
        self.sock.connect(self.host)


def request(path, route, body=None):
    conn = Local(path)
    try:
        conn.request('POST' if body else 'GET', route,
                     json.dumps(body) if body else None, {'Content-Type': 'application/json', 'Host': 'localhost'})
        response = conn.getresponse()
        data = json.loads(response.read())
        if response.status != 200:
            raise ValueError(data)
        return data
    finally:
        conn.close()


class Engine:
    def __init__(self, models, name, resident):
        self.bge = name == 'bge'
        self.resident = resident
        self.args = ['--offline', '-m', str(models / (name + '.gguf')),
                     '-c', '512' if self.bge else '2048', '-t', '3']
        if self.bge:
            self.args += ['--pooling', 'cls', '-ngl', '0']
        self.pid = None

    @contextmanager
    def start(self, path):
        self.path = path
        if not self.resident:
            yield
            return
        args = ['llama-server', *self.args, '--host', path, '--no-webui',
                '--no-cache-prompt', '-np', '1']
        if self.bge:
            args += ['--embedding']
        with sp.Popen(args, stdout=sp.DEVNULL, stderr=sp.DEVNULL) as process:
            self.pid = process.pid
            try:
                deadline = monotonic() + 60
                while process.poll() is None and monotonic() < deadline:
                    try:
                        if request(path, '/health')['status'] == 'ok':
                            break
                    except (OSError, ValueError):
                        pass
                    sleep(.01)
                else:
                    raise RuntimeError('llama-server failed to start')
                yield
            finally:
                process.kill()
                self.pid = None

    def cli(self, args):
        with sp.Popen(args, stdout=sp.PIPE, stderr=sp.DEVNULL) as process:
            self.pid = process.pid
            try:
                result, _ = process.communicate(timeout=120)
                if process.returncode:
                    raise RuntimeError(process.returncode)
                return result.decode()
            finally:
                process.kill()
                self.pid = None

    def infer(self, texts):
        if self.bge:
            if self.resident:
                rows = request(self.path, '/v1/embeddings', {'input': texts})['data']
                vectors = [row['embedding'] for row in rows]
            else:
                vectors = json.loads(self.cli(['llama-embedding', *self.args, '--no-escape',
                    '--embd-separator', '\n', '--embd-output-format', 'array', '-p', '\n'.join(texts)]))
            assert len(vectors) == len(texts) and all(len(v) == 384 for v in vectors)
        else:
            prompt = ('<|im_start|>system\nClassify this bookmark. Return only JSON with category, tags '
                      'and a one sentence summary.<|im_end|>\n<|im_start|>user\n' + texts[0] +
                      '<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n')
            if self.resident:
                result = request(self.path, '/completion', {'prompt': prompt, 'temperature': 0,
                                                          'n_predict': 110})['content']
            else:
                result = self.cli(['llama-completion', *self.args, '--no-display-prompt', '--temp',
                                   '0', '-n', '110', '-no-cnv', '-p', prompt])
            assert result.strip()


def trial(models, name, resident, directory):
    index = Engine(models, name, resident)
    search = index if resident and index.bge else Engine(models, 'bge', resident)
    count, batch = (16, 8) if index.bge else (4, 1)
    samples, queries = [], []
    stop = Event()

    def sample():
        while not stop.wait(.02):
            if index.pid:
                result = sp.run(['ps', '-o', 'rss=', '-p', str(index.pid)], capture_output=True)
                if result.stdout.strip():
                    samples.append(int(result.stdout))

    def work(i):
        index.infer([f'Guide {i}-{j} to gardening. How to prepare soil and plant carrots in early spring.'
                     for j in range(batch)])

    with ExitStack() as stack, ThreadPoolExecutor(1) as pool:
        sampler = Thread(target=sample)
        sampler.start()
        stack.callback(sampler.join)
        stack.callback(stop.set)
        start = monotonic()
        stack.enter_context(index.start(directory + '/' + name + '.sock'))
        work(0)
        first = monotonic() - start
        if search is not index:
            stack.enter_context(search.start(directory + '/query.sock'))
        start = monotonic()
        for i in range(count):
            job = pool.submit(work, i + 1)
            sleep(.005)
            then = monotonic()
            search.infer([f'Spring vegetables {i}'])
            queries.append(monotonic() - then)
            job.result()
        elapsed = monotonic() - start
        print(name, 'resident' if resident else 'CLI',
              f'first {first*1000:.0f} ms, {batch*count/elapsed:.2f} items/s, '
              f'query median {median(queries)*1000:.1f} ms, max {max(queries)*1000:.1f} ms, '
              f'index peak {max(samples)/1024:.1f} MiB RSS', flush=True)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(dir='/tmp') as folder:
        for model in ['bge', 'qwen']:
            for persistent in [False, True]:
                trial(Path(sys.argv[1]), model, persistent, folder)
