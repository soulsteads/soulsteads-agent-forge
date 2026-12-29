# Same-executable native desktop preview (Linux)

The standard `./build.sh` (or `./build.sh --headless`) and every existing release/container remain headless and do not require GTK or WebKit. The headless `soulsteads-forge app` prints the selected dashboard URL and eligible private first-owner launcher; it never searches for a separate desktop helper. It does not start Forge or connect to PostgreSQL.

On a Linux graphical build host, use Rust 1.100, Python 3, Git, a native C build environment, GTK 3, WebKitGTK 4.1 (2.40+), libsoup 3 and ordinary Tauri desktop development prerequisites. Use a clean tracked source checkout. Build the same primary executable name:

```bash
./build.sh --native-desktop --install-dir /absolute/install/bin
```

Configure your dedicated PostgreSQL database and start Forge using its ordinary setup or existing home. Run installed `soulsteads-forge app` in your graphical session or open the printed browser URL. The desktop window talks to the selected local authenticated Forge dashboard. It does not start a service or grant agent authority.

The GUI-only source stage uses immutable provisional Platform union `b52cc5b819d23e0af8194ae15b901fdd048addef`, verifies its archive SHA-256 and generated assets. Forge's normal root Cargo files remain unchanged. The isolated graphical overlay explicitly upgrades getrandom 0.2.10→0.2.17 and sha2 0.10.8→0.10.9 to resolve Platform's exact patch-level requirements, validated against official registry archives. The GUI lock also resolves compatible zeroize 1.9.1→1.9.2; no existing dependency is downgraded. Both upgraded crates retain their dual MIT/Apache license terms and the same public APIs used by Forge. See the actual release qualification before distributing a GUI artifact.

This is a source-build preview, not a published native GUI archive or macOS native qualification. The current Bash installer continues to select official existing releases without inferring GUI support or installing OS libraries.
