"""Exercise an installed Rnote through stylus input, keyboard and the system document picker."""
import gzip
import io
import json
import math
import re
import subprocess
import time
import traceback
import xml.etree.ElementTree as ET
from pathlib import Path
from PIL import Image, ImageChops

results = Path("android-test-results")
package = "com.github.flxzt.rnote"
filename = "RnoteAndroidTest.rnote"


def adb(*args, binary=False):
    return subprocess.check_output(["adb", *args], text=not binary)


def key(*keys):
    command = "keycombination" if len(keys) > 1 else "keyevent"
    adb("shell", "input", command, *keys)


def picker_node(predicate):
    path = "/sdcard/rnote-ui.xml"
    deadline = time.monotonic() + 45
    labels = []
    while time.monotonic() < deadline:
        # DocumentsUI can have no accessibility root while it takes focus
        # from Rnote or the IME. Never reuse a dump from a previous window.
        adb("shell", "rm", "-f", path)
        try:
            adb("shell", "uiautomator", "dump", path)
            doc = adb("exec-out", "cat", path)
            root = ET.fromstring(doc)
        except (ET.ParseError, subprocess.CalledProcessError):
            time.sleep(0.4)
            continue
        (results / "document-picker.xml").write_text(doc)
        nodes = list(root.iter("node"))
        labels = [n.get("text") or n.get("content-desc") for n in nodes]
        for node in nodes:
            if predicate(node.attrib):
                return node.attrib
        time.sleep(0.4)
    raise RuntimeError(f"Android document picker control did not appear. Visible labels: {list(filter(None, labels))}")


def tap(node):
    x0, y0, x1, y1 = map(int, re.findall(r"\d+", node["bounds"]))
    adb("shell", "input", "tap", str((x0 + x1) // 2), str((y0 + y1) // 2))


def stroke(y):
    adb("shell", "input", "stylus", "swipe", "420", str(y), "860", str(y + 90), "320")
    time.sleep(0.6)


def read_notebook(remote, count):
    for _ in range(24):
        try:
            data = adb("exec-out", "cat", remote, binary=True)
            notebook = json.loads(gzip.decompress(data))
            def brush_count(obj):
                if isinstance(obj, dict):
                    return sum((key == "brushstroke") + brush_count(val) for key, val in obj.items())
                if isinstance(obj, list):
                    return sum(map(brush_count, obj))
                return 0
            actual = brush_count(notebook)
            if actual == count:
                return data
        except (OSError, EOFError, ValueError):
            pass
        time.sleep(0.5)
    raise AssertionError(f"Expected {count} persisted brush strokes in {remote}")


def check_ink(name, bounds):
    image_path = results / name
    image_path.write_bytes(adb("exec-out", "screencap", "-p", binary=True))
    with Image.open(image_path) as image:
        colors = image.convert("RGB").crop(bounds).getcolors(1_000_000)
        dark = sum(n for n, rgb in colors if max(rgb) < 120)
        placeholder = sum(n for n, rgb in colors if rgb == (255, 105, 180))
        print(f"{name}: {dark} ink pixels, {placeholder} unsupported-transform pixels", flush=True)
        return dark > 30 and placeholder == 0

def wait_window():
    for _ in range(40):
        if "Notebook window mapped" in adb("logcat", "-d", "-s", "Rnote:I"):
            time.sleep(0.4)
            return
        time.sleep(0.4)
    raise RuntimeError("Rnote did not open a notebook window")


def saved_ink():
    stroke(650)
    first_visible = check_ink("first-stroke.png", (410, 640, 875, 755))
    # The tablet header's Save button. Exercise the normal touch path, then use
    # hardware keyboard shortcuts to reopen and save after the restart.
    adb("shell", "input", "tap", "1147", "64")
    field = picker_node(lambda n: n["class"] == "android.widget.EditText")
    tap(field)
    print("Opened Android's save picker", flush=True)
    key("KEYCODE_CTRL_LEFT", "KEYCODE_A")
    adb("shell", "input", "text", filename)
    tap(picker_node(lambda n: n["text"].upper() == "SAVE" and n["enabled"] == "true"))
    remote = ""
    for _ in range(15):
        found = adb("shell", f"find /sdcard/ -maxdepth 1 -iname {filename}; "
                    "for base in /sdcard/Download /sdcard/Documents "
                    "/sdcard/Android/data/com.github.flxzt.rnote/files/share/Notebooks; do "
                    f'if [ -d "$base" ]; then find "$base" -iname {filename}; fi; done').splitlines()
        remote = next((line.strip() for line in found if line.strip().endswith(filename)), "")
        if remote:
            break
        time.sleep(0.5)
    if not remote:
        raise RuntimeError("Could not find the note written by DocumentsUI")
    first = read_notebook(remote, 1)
    (results / "first-save.rnote").write_bytes(first)
    print("Verified one saved brush stroke in " + remote, flush=True)

    adb("shell", "am", "force-stop", package)
    adb("logcat", "-c", "-s", "Rnote:I")
    adb("shell", "am", "start", "-W", "-n", package + "/org.gtk.android.ToplevelActivity")
    wait_window()
    key("KEYCODE_CTRL_LEFT", "KEYCODE_O")
    tap(picker_node(lambda n: n["text"] == filename))
    time.sleep(1)
    stroke(920)
    key("KEYCODE_CTRL_LEFT", "KEYCODE_S")
    second = read_notebook(remote, 2)
    (results / "reopened-and-edited.rnote").write_bytes(second)
    second_visible = check_ink("reopened-and-edited.png", (410, 910, 875, 1035))
    assert first_visible and second_visible, "The persisted strokes should also be visible on the canvas"
    print("PASS: A stylus stroke survived saving, process restart, reopening through DocumentsUI, editing and resaving.")
    return remote


def hold_rectangle(remote):
    # Draw a slightly uneven closed shape, hold the pen down, and examine the
    # actual saved geometry. A rectangle must have its fourth segment.
    points = [(450, 1100), (452, 1101), (510, 1098), (605, 1103), (690, 1100),
              (695, 1140), (696, 1195), (698, 1260), (635, 1264), (545, 1258),
              (454, 1261), (449, 1215), (453, 1155), (452, 1104)]
    commands = [f"input stylus motionevent DOWN {points[0][0]} {points[0][1]}"]
    commands.extend(f"input stylus motionevent MOVE {x} {y}" for x, y in points[1:])
    commands.extend(["sleep 0.8", "input stylus motionevent UP 452 1104"])
    adb("shell", "\n".join(commands))
    time.sleep(0.5)
    key("KEYCODE_CTRL_LEFT", "KEYCODE_S")
    shape_note = read_notebook(remote, 3)
    (results / "held-rectangle.rnote").write_bytes(shape_note)

    def closed_rectangle(item):
        if isinstance(item, list):
            return any(map(closed_rectangle, item))
        if isinstance(item, dict):
            if "brushstroke" in item:
                path = item["brushstroke"]["path"]
                seg = path["segments"]
                return (len(seg) == 4 and all("lineto" in edge for edge in seg)
                        and seg[-1]["lineto"]["end"]["pos"] == path["start"]["pos"])
            return any(map(closed_rectangle, item.values()))
        return False

    assert closed_rectangle(json.loads(gzip.decompress(shape_note))), "Holding did not produce four connected sides"
    print("PASS: Holding a freehand rectangle saved a closed four-sided shape.", flush=True)


def twist(remote, degrees, expected):
    adb("shell", "CLASSPATH=/data/local/tmp/rnote-gestures.jar", "app_process", "/system/bin",
        "NotebookGestureTest", str(degrees))
    time.sleep(0.4)
    key("KEYCODE_CTRL_LEFT", "KEYCODE_S")
    deadline = time.monotonic() + 6
    measured = None
    while time.monotonic() < deadline:
        try:
            data = adb("exec-out", "cat", remote, binary=True)
            snapshot = json.loads(gzip.decompress(data))["data"]["engine_snapshot"]
            measured = math.degrees(snapshot["camera"]["rotation"])
            if math.isclose(abs(measured), expected, abs_tol=0.01):
                print(f"Two-finger twist {degrees}° saved canvas rotation {measured}°", flush=True)
                return
        except (OSError, EOFError, ValueError):
            pass
        time.sleep(0.25)
    raise AssertionError(f"Expected {expected}° snapped rotation. Measured {measured}°")


def snapped_rotation(remote):
    twist(remote, 88, 90)
    twist(remote, 88, 180)
    twist(remote, -177, 0)


def sidebar_icon(icon):
    # Match the original Rnote icon; the sidebar centers itself according to
    # the active tool and the space left by Android's keyboard.
    source = Path("crates/rnote-ui/data/icons/scalable/actions") / f"{icon}-symbolic.svg"
    png = subprocess.check_output(["rsvg-convert", "-w", "48", "-h", "48", str(source)])
    template = Image.open(io.BytesIO(png)).getchannel("A")
    template = template.crop(template.getbbox())
    screen = Image.open(io.BytesIO(adb("exec-out", "screencap", "-p", binary=True))).convert("L")
    left, top, right, bottom = (27, 200, 77, 1580)
    mask = screen.crop((left, top, right, bottom)).point(lambda p: 255 if p < 128 else 0)
    rows = [y for y, occupied in enumerate(mask.getprojection()[1]) if occupied]
    groups = []
    for y in rows:
        if groups and y - groups[-1][-1] <= 5:
            groups[-1].append(y)
        else:
            groups.append([y])
    matches = []
    for group in groups:
        y = group[0]
        band = mask.crop((0, y, mask.width, group[-1] + 1))
        box = band.getbbox()
        if not box:
            continue
        glyph = band.crop(box)
        if min(glyph.size) < 6 or max(glyph.size) > 36:
            continue
        ref = template.resize(glyph.size, Image.Resampling.LANCZOS).point(lambda p: 255 if p >= 128 else 0)
        intersection = ImageChops.darker(ref, glyph).histogram()[255]
        union = ImageChops.lighter(ref, glyph).histogram()[255]
        matches.append((intersection / max(union, 1), left + (box[0] + box[2]) // 2,
                        top + y + (box[1] + box[3]) // 2))
    score, x, y = max(matches, default=(0, 0, 0))
    if score < 0.7:
        raise AssertionError(f"No visible {icon} control (best match {score:.2f})")
    adb("shell", "input", "tap", str(x), str(y))


def dismiss_stylus_tutorial():
    # Fresh Google APIs images can put Gboard's first-use lesson in front of
    # the notebook. Its training field would receive the injected keystrokes.
    time.sleep(1.4)
    path = "/sdcard/rnote-keyboard.xml"
    adb("shell", "uiautomator", "dump", path)
    doc = adb("exec-out", "cat", path)
    if doc.lstrip().startswith("<"):
        (results / "keyboard.xml").write_text(doc)
        nodes = list(ET.fromstring(doc).iter("node"))
        if any("try out your stylus" in n.get("text", "").lower() for n in nodes):
            cancel = next(n for n in nodes if n.get("text", "").lower() == "cancel")
            tap(cancel.attrib)
            time.sleep(0.6)
            return
    # Some IME windows are excluded from accessibility dumps. Verify the
    # tutorial's heading in the screenshot before tapping its Cancel button.
    screen = adb("exec-out", "screencap", "-p", binary=True)
    with Image.open(io.BytesIO(screen)) as image:
        heading = image.crop((305, 1090, 975, 1182))
    data = io.BytesIO()
    heading.save(data, "PNG")
    text = subprocess.check_output(["tesseract", "stdin", "stdout", "--psm", "7"],
                                   input=data.getvalue(), stderr=subprocess.DEVNULL).decode()
    if "try out your stylus" in text.lower():
        adb("shell", "input", "tap", "820", "1690")
        time.sleep(0.6)


def formatted_text(remote):
    adb("shell", "input", "tap", "545", "1686")
    time.sleep(0.4)
    adb("shell", "input", "stylus", "tap", "480", "670")
    dismiss_stylus_tutorial()
    adb("shell", "input", "text", "AndroidNotebook")
    key("KEYCODE_CTRL_LEFT", "KEYCODE_A")
    time.sleep(0.4)
    (results / "typewriter.png").write_bytes(adb("exec-out", "screencap", "-p", binary=True))
    for icon in ("text-bold", "text-italic", "text-underline", "text-align-end"):
        sidebar_icon(icon)
    key("KEYCODE_CTRL_LEFT", "KEYCODE_S")
    for _ in range(18):
        time.sleep(0.3)
        data = adb("exec-out", "cat", remote, binary=True)
        try:
            records = json.loads(gzip.decompress(data))["data"]["engine_snapshot"]["stroke_components"]
        except (OSError, EOFError, ValueError):
            continue
        for record in records:
            item = (record.get("value") or {}).get("textstroke", {})
            if item.get("text") != "AndroidNotebook":
                continue
            style = item["text_style"]
            attrs = [r["attribute"] for r in style["ranged_text_attributes"]
                     if r["range"] == {"start": 0, "end": len(item["text"])}]
            if (style["alignment"] == "end" and any(a.get("font_weight", 0) >= 600 for a in attrs)
                    and {"font_style": "italic"} in attrs and {"underline": True} in attrs):
                (results / "formatted-text.rnote").write_bytes(data)
                print("PASS: The Typewriter sidebar saved bold, italic, underlined and right-aligned text.", flush=True)
                return
    (results / "typewriter-result.rnote").write_bytes(data)
    raise AssertionError("The notebook did not contain text with the selected sidebar formatting")


def touch_typewriter(remote):
    # Switch away and back so the previous selection is no longer active.
    key("KEYCODE_CTRL_LEFT", "KEYCODE_1")
    key("KEYCODE_CTRL_LEFT", "KEYCODE_3")
    time.sleep(0.5)
    adb("shell", "input", "touchscreen", "tap", "350", "525")
    time.sleep(0.7)
    adb("shell", "input", "text", "Finger")
    key("KEYCODE_CTRL_LEFT", "KEYCODE_S")
    for _ in range(18):
        time.sleep(0.3)
        data = adb("exec-out", "cat", remote, binary=True)
        try:
            records = json.loads(gzip.decompress(data))["data"]["engine_snapshot"]["stroke_components"]
        except (OSError, EOFError, ValueError):
            continue
        texts = [(r.get("value") or {}).get("textstroke", {}).get("text") for r in records]
        if "AndroidNotebook" in texts and "Finger" in texts:
            (results / "touch-typewriter.rnote").write_bytes(data)
            print("PASS: A finger tap created an independent text box while touch drawing was off.", flush=True)
            return
    (results / "touch-typewriter-result.rnote").write_bytes(data)
    raise AssertionError("A finger tap did not place the Typewriter caret")


def open_lecture():
    # Open an unmodified desktop lecture through Android's document provider.
    # This notebook has continuous vertical pages, which enables the page badge.
    lecture = "RnoteDesktopLecture.rnote"
    workspace = f"/sdcard/Android/data/{package}/files/share/Notebooks"
    adb("shell", "mkdir", "-p", workspace)
    adb("push", "misc/screenshots-pages/lecture_note_2.rnote", workspace + "/" + lecture)
    adb("shell", "am", "force-stop", package)
    uri = f"content://{package}.notebooks/document/notebooks%2F{lecture}"
    adb("shell", "am", "start", "-W", "-a", "android.intent.action.VIEW",
        "-d", uri, "-t", "application/rnote", "-n", package + "/org.gtk.android.ToplevelActivity")


def page_label(name):
    image_path = results / name
    image_path.write_bytes(adb("exec-out", "screencap", "-p", binary=True))
    with Image.open(image_path) as screen:
        label = screen.convert("L").crop((1070, 115, 1246, 187)).resize((704, 288))
    data = io.BytesIO()
    label.save(data, "PNG")
    text = subprocess.check_output(["tesseract", "stdin", "stdout", "--psm", "7", "-c",
                                    "tessedit_char_whitelist=0123456789/"],
                                   input=data.getvalue(), stderr=subprocess.DEVNULL).decode()
    match = re.search(r"(\d+)\s*/\s*(\d+)", text)
    return tuple(map(int, match.groups())) if match else None

def wait_page(name, target):
    for _ in range(14):
        page = page_label(name)
        if page and page[1] >= 2 and (target is None or page[0] == target):
            return page
        time.sleep(0.4)
    raise AssertionError(f"Page indicator did not show the expected page {target}")

def jump_and_focus():
    page, total = wait_page("desktop-notebook.png", None)
    target_page = 2 if page != 2 else 1
    adb("shell", "input", "tap", "1165", "148")
    time.sleep(0.5)
    key("KEYCODE_CTRL_LEFT", "KEYCODE_A")
    adb("shell", "input", "text", str(target_page))
    key("KEYCODE_ENTER")
    assert wait_page("jump-to-page.png", target_page)[1] == total
    adb("shell", "input", "tap", "184", "64")
    time.sleep(0.5)
    assert page_label("focus-mode.png") is None
    adb("shell", "input", "tap", "184", "64")
    assert wait_page("leave-focus.png", target_page)[1] == total
    print("PASS: Desktop lecture opened, Enter jumped to a page, and focus mode hid and restored the page indicator.", flush=True)


# Capture only the document, excluding the pointer, system bars, and toolbars.
# Compare immediately after the finger lifts, during deceleration, and at rest.
def paper():
    data = adb("exec-out", "screencap", "-p", binary=True)
    with Image.open(io.BytesIO(data)) as frame:
        return frame.convert("L").crop((350, 365, 980, 1285))

def changed_fraction(first, second):
    histogram = ImageChops.difference(first, second).histogram()
    return sum(histogram[8:]) / sum(histogram)

def finger_scroll():
    adb("shell", "input", "touchscreen", "swipe", "630", "1080", "630", "780", "190")
    at_lift = paper()
    time.sleep(0.14)
    coasting = paper()
    at_lift.save(results / "paper-at-lift.png")
    coasting.save(results / "paper-coasting.png")
    moving = changed_fraction(at_lift, coasting)
    assert moving > 0.0008, f"Paper did not move after the finger lifted ({moving:.4f})"
    # Wait for two consecutive still samples. Software-rendered emulator
    # frames can arrive late even after the camera has stopped moving.
    previous = coasting
    consecutive = 0
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        time.sleep(0.25)
        frame = paper()
        resting = changed_fraction(previous, frame)
        consecutive = consecutive + 1 if resting < min(0.0005, moving / 4) else 0
        if consecutive >= 2:
            frame.save(results / "paper-at-rest.png")
            print(f"PASS: Paper moved after release ({moving:.4f}) and came to rest ({resting:.4f}).", flush=True)
            return
        previous = frame
    raise AssertionError("Paper did not come to rest after the swipe")


def phone_theme(mode, dark):
    adb("shell", "cmd", "uimode", "night", mode)
    target = results / ("phone-dark.png" if dark else "phone-light.png")
    for _ in range(24):
        time.sleep(0.4)
        target.write_bytes(adb("exec-out", "screencap", "-p", binary=True))
        with Image.open(target) as image:
            # The most frequent header color excludes button icons and the title.
            header = image.convert("L").crop((130, 90, 920, 127)).histogram()
            background = max(range(256), key=header.__getitem__)
            if image.size == (1080, 1920) and (background < 120) == dark:
                assert package in adb("shell", "dumpsys", "activity", "activities").split("topResumedActivity=")[1].splitlines()[0]
                return
    raise AssertionError(f"Phone header did not follow Android night mode {mode}")

def phone_layout():
    adb("shell", "wm", "size", "1080x1920")
    adb("shell", "wm", "density", "420")
    phone_theme("yes", True)
    phone_theme("no", False)
    def palette():
        with Image.open(io.BytesIO(adb("exec-out", "screencap", "-p", binary=True))) as frame:
            return frame.convert("L").crop((180, 282, 940, 345))
    before = palette()
    adb("shell", "input", "touchscreen", "swipe", "930", "318", "300", "318", "300")
    time.sleep(0.6)
    assert changed_fraction(before, palette()) > 0.05, "Extra palette colors must be reachable on a phone"
    print("PASS: Rnote stayed open on a phone-sized screen in light and dark modes.", flush=True)


def print_preview():
    key("KEYCODE_CTRL_LEFT", "KEYCODE_P")
    for _ in range(35):
        time.sleep(0.5)
        resumed = adb("shell", "dumpsys", "activity", "activities").partition("topResumedActivity=")[2]
        if "printspooler" in resumed.partition("\n")[0]:
            time.sleep(1.5)
            (results / "print-preview.png").write_bytes(adb("exec-out", "screencap", "-p", binary=True))
            key("KEYCODE_BACK")
            print("PASS: The desktop lecture launched Android print preview.", flush=True)
            return
    raise AssertionError("Android did not open print preview")


failures = []
def check(name, operation, *args):
    try:
        return operation(*args)
    except Exception:
        failures.append(name)
        traceback.print_exc()
        (results / f"failure-{name}.png").write_bytes(adb("exec-out", "screencap", "-p", binary=True))
        return None


remote_note = check("notebook-round-trip", saved_ink)
if remote_note:
    check("held-rectangle", hold_rectangle, remote_note)
    check("two-finger-rotation", snapped_rotation, remote_note)
    check("typewriter", formatted_text, remote_note)
    check("finger-typewriter", touch_typewriter, remote_note)
open_lecture()
check("page-navigation", jump_and_focus)
check("finger-scrolling", finger_scroll)
check("phone-layout", phone_layout)
check("print-preview", print_preview)
if failures:
    raise SystemExit("Failed Android checks: " + ", ".join(failures))
