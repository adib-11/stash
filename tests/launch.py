"""Start the installed app, check that it stays open and save a screenshot. Needs Pillow."""
import subprocess
import sys
import time

from PIL import ImageGrab

app = subprocess.Popen([sys.argv[1]])
try:
    time.sleep(20)
    assert app.poll() is None, f"Stash exited with {app.returncode}"
    ImageGrab.grab().save(sys.argv[2])
finally:
    app.kill()
print("Stash stayed open")
