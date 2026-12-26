#!/usr/bin/python3
"""Per-user setup for the Linux AppImage release."""
import shutil
import subprocess
import tempfile
import threading
from pathlib import Path

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk

SOURCE = Path(__file__).resolve().parent
DATA = Path(GLib.get_user_data_dir())
APP = DATA / "QuireHut" / "QuireHut.AppImage"
ENTRY = DATA / "applications" / "studio.quirehut.AppImage.desktop"
# Where earlier versions of this setup put the application and its menu entry.
EARLIER = (DATA / "applications" / "studio.foliofern.AppImage.desktop",
           DATA / "foliofern-studio" / "FolioFern-Studio.AppImage")


def install():
    APP.parent.mkdir(parents=True, exist_ok=True)
    ENTRY.parent.mkdir(parents=True, exist_ok=True)
    icon = APP.with_name("icon.png")
    # Quote Exec according to the desktop entry specification before KeyFile escaping.
    path = str(APP).replace("%", "%%")
    for char in ('\\', '"', '$', '`'):
        path = path.replace(char, '\\' + char)
    entry = GLib.KeyFile()
    for key, value in {
        "Type": "Application", "Name": "QuireHut", "Icon": str(icon),
        "Exec": f'"{path}" %F', "Categories": "Office;Graphics;",
        "MimeType": (
            "application/pdf;text/markdown;image/jpeg;image/png;image/webp;image/tiff;"
            "image/bmp;image/gif;image/heic;image/heif;image/avif;image/svg+xml;"
            "image/vnd.microsoft.icon;image/vnd.adobe.photoshop;"
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document;"
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet;"
            "application/vnd.openxmlformats-officedocument.presentationml.presentation;"
            "application/vnd.oasis.opendocument.text;"
            "application/vnd.oasis.opendocument.spreadsheet;"
            "application/vnd.oasis.opendocument.presentation;application/msword;"
            "application/vnd.ms-excel;application/vnd.ms-powerpoint;application/rtf;"
            "text/csv;text/html;text/plain;video/mp4;video/quicktime;video/x-matroska;"
            "video/x-msvideo;video/webm;video/x-m4v;video/mpeg;video/mp2t;video/x-flv;"
            "video/ogg;video/x-ms-wmv;video/3gpp;audio/mpeg;audio/x-wav;audio/flac;"
            "audio/aac;audio/mp4;audio/ogg;audio/opus;audio/x-matroska;audio/x-ms-wma;"
            "audio/x-aiff;audio/ac3;"
        ),
    }.items():
        entry.set_string("Desktop Entry", key, value)
    # Stage beside the destination so an interrupted copy preserves the existing app.
    with tempfile.TemporaryDirectory(dir=APP.parent) as temp:
        binary = Path(temp) / APP.name
        shutil.copyfile(SOURCE / APP.name, binary)
        binary.chmod(0o755)
        artwork = Path(temp) / icon.name
        shutil.copyfile(SOURCE / icon.name, artwork)
        artwork.replace(icon)
        binary.replace(APP)
    entry.save_to_file(str(ENTRY))
    # Only once the new one is in place, so that the menu keeps one entry.
    for path in EARLIER:
        path.unlink(missing_ok=True)
    # Some file managers look up Open With choices in a cache.
    refresh = shutil.which("update-desktop-database")
    if refresh:
        subprocess.run([refresh, str(ENTRY.parent)], check=True)


class Setup(Gtk.Window):
    def __init__(self):
        super().__init__(title="QuireHut")
        self.connect("destroy", Gtk.main_quit)
        self.connect("delete-event", lambda *_: not self.action.get_sensitive())
        self.set_icon_from_file(str(SOURCE / "icon.png"))
        row = Gtk.Box()
        self.add(row)
        row.pack_start(Gtk.Image.new_from_file(str(SOURCE / "sidebar.bmp")), False, False, 0)
        panel = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=18, border_width=28)
        row.pack_start(panel, True, True, 0)
        self.heading = Gtk.Label(xalign=0)
        self.heading.set_markup("<big><b>Set up QuireHut</b></big>")
        panel.pack_start(self.heading, False, False, 0)
        self.info = Gtk.Label(xalign=0, yalign=0, selectable=True, wrap=True,
                              max_width_chars=42, width_chars=34)
        self.info.set_text("Edit PDFs and pictures offline. Setup adds QuireHut "
                           "to your applications menu for this account only.\n\n" + str(APP.parent))
        panel.pack_start(self.info, True, True, 0)
        buttons = Gtk.Box(spacing=10, halign=Gtk.Align.END)
        panel.pack_end(buttons, False, False, 0)
        self.cancel = Gtk.Button(label="Cancel")
        self.cancel.connect("clicked", lambda _: self.close())
        buttons.add(self.cancel)
        self.action = Gtk.Button(label="Update" if APP.exists() else "Install")
        self.action.get_style_context().add_class("suggested-action")
        self.action.connect("clicked", self.start)
        buttons.add(self.action)
        self.done = False

    def start(self, button):
        if self.done:
            self.close()
            return
        self.cancel.set_sensitive(False)
        button.set_sensitive(False)
        button.set_label("Installing…")
        threading.Thread(target=self.copy).start()

    def copy(self):
        try:
            install()
        except (OSError, GLib.Error, subprocess.CalledProcessError) as error:
            GLib.idle_add(self.finish, str(error))
        else:
            GLib.idle_add(self.finish, None)

    def finish(self, error):
        self.action.set_sensitive(True)
        self.cancel.set_sensitive(True)
        if error:
            self.info.set_text(error)
            self.action.set_label("Retry")
            return
        self.done = True
        self.heading.set_markup("<big><b>QuireHut is ready</b></big>")
        self.info.set_text("Open QuireHut from your applications menu. "
                           "You can now remove the extracted setup folder.")
        self.cancel.hide()
        self.action.set_label("Finish")


if __name__ == "__main__":
    window = Setup()
    window.show_all()
    Gtk.main()
