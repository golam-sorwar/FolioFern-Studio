"""Run under xvfb with the extracted setup directory as the working directory."""
import json
import os
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))
with tempfile.TemporaryDirectory() as home:
    os.environ["XDG_DATA_HOME"] = str(Path(home) / "User data")
    import install
    from gi.repository import Gio

    window = install.Setup()
    window.show_all()

    def check_progress():
        if window.done or window.action.get_sensitive():
            install.Gtk.main_quit()
            return False
        return True

    window.action.clicked()
    install.GLib.timeout_add(100, check_progress)
    install.GLib.timeout_add_seconds(60, install.Gtk.main_quit)
    install.Gtk.main()
    assert window.done, window.info.get_text()
    assert os.access(install.APP, os.X_OK)
    launcher = Gio.DesktopAppInfo.new_from_filename(str(install.ENTRY))
    assert launcher.supports_files()
    assert launcher.get_commandline() == f'"{install.APP}" %F'
    config = Path(__file__).resolve().parents[1] / "apps/desktop/src-tauri/tauri.conf.json"
    types = json.loads(config.read_text())["bundle"]["fileAssociations"]
    assert set(launcher.get_supported_types()) == {t["mimeType"] for t in types}
    assert install.Setup().action.get_label() == "Update"
    install.install()
    (install.SOURCE / install.APP.name).unlink()
    try:
        install.install()
    except FileNotFoundError:
        assert install.APP.is_file()
    else:
        raise AssertionError("Setup accepted a missing AppImage")
