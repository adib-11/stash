"""Start the installed app, check that it stays open and draws, and save a screenshot. Needs Pillow."""
import subprocess
import sys
import time

from PIL import ImageGrab

app = subprocess.Popen([sys.argv[1]])
try:
    time.sleep(20)
    assert app.poll() is None, f"Stash exited with {app.returncode}"
    screen = ImageGrab.grab().convert("RGB")
    screen.save(sys.argv[2])
    assert screen.getcolors(1000) is None, "The screen is blank"
finally:
    app.kill()
print("Stash opened")
