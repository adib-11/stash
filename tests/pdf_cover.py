"""Run with python3 tests/pdf_cover.py [path/to/stash-preview] or with pdftoppm on PATH."""
import subprocess
import sys


def document():
    # Page two is landscape. The first page alone should produce a portrait JPEG.
    data = bytearray(b"%PDF-1.4\n")
    offsets = []
    paint = b"0 0 1 rg 20 20 100 150 re f\n"
    for obj in [
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>",
        b"<</Type/Page/Parent 2 0 R/Resources<<>>/MediaBox[0 0 200 400]/Contents 5 0 R>>",
        b"<</Type/Page/Parent 2 0 R/Resources<<>>/MediaBox[0 0 400 200]/Contents 5 0 R>>",
        b"<</Length %d>>\nstream\n" % len(paint) + paint + b"endstream",
    ]:
        offsets.append(len(data))
        data.extend(b"%d 0 obj\n%s\nendobj\n" % (len(offsets), obj))
    xref = len(data)
    data.extend(b"xref\n0 6\n0000000000 65535 f \n")
    for offset in offsets:
        data.extend(b"%010d 00000 n \n" % offset)
    data.extend(b"trailer\n<</Root 1 0 R/Size 6>>\nstartxref\n%d\n%%%%EOF\n" % xref)
    return data


def renderer(page=None):
    if len(sys.argv) > 1:
        return [sys.argv[1], "--pdf"] + ([] if page is None else [str(page)])
    number = str(page or 1)
    return ["pdftoppm", "-f", number, "-l", number, "-singlefile",
            "-scale-to", "800" if page is None else "1800", "-jpeg", "-"]


if __name__ == "__main__":
    jpeg = subprocess.check_output(renderer(), input=document(), timeout=10)
    assert jpeg.startswith(b"\xff\xd8") and jpeg.endswith(b"\xff\xd9")
    assert jpeg.count(b"\xff\xd8") == 1
    frame = jpeg.index(b"\xff\xc0")
    assert jpeg[frame+5:frame+9] == b"\x03\x20\x01\x90"
    print("First page only, 400 × 800 JPEG")

    jpeg = subprocess.check_output(renderer(2), input=document(), timeout=10)
    frame = jpeg.index(b"\xff\xc0")
    assert jpeg[frame+5:frame+9] == b"\x03\x84\x07\x08"
    assert subprocess.run(renderer(3), input=document(), capture_output=True, timeout=10).returncode != 0
    print("Second page rendered offline at 1800 × 900, missing page rejected")
