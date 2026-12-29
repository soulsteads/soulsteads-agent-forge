"""Prepare the GUI-only Forge manifest and dispatch in a private source stage."""
from pathlib import Path
import shutil
import sys

root = Path(sys.argv[1])
manifest = root / "Cargo.toml"
text = manifest.read_text()
marker = "[features]\n"
pins = {'getrandom = "=0.2.10"': 'getrandom = "=0.2.17"',
        'sha2 = "=0.10.8"': 'sha2 = "=0.10.9"'}
if text.count(marker) != 1 or any(text.count(old) != 1 for old in pins):
    raise SystemExit("Forge manifest changed; review the GUI overlay and exact lock.")
for old, new in pins.items():
    text = text.replace(old, new)
text = text.replace(
    marker, marker + 'native-desktop = ["dep:soulsteads-platform-desktop-preview"]\n'
)
text += (
    '\n[target.\'cfg(target_os = "linux")\'.dependencies]\n'
    'soulsteads-platform-desktop-preview = { path = "../platform/desktop", optional = true, features = ["product-app"] }\n'
)
manifest.write_text(text)
shutil.copyfile(root / "gui" / "Cargo.lock", root / "Cargo.lock")
shutil.copyfile(root / "gui" / "desktop_dispatch.rs", root / "src" / "desktop_dispatch.rs")
