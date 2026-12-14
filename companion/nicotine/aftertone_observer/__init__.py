# SPDX-License-Identifier: GPL-3.0-or-later
"""Nicotine+ completion observer. No commands are accepted from Aftertone."""

import json
import os
from pathlib import Path
import stat
from uuid import uuid4

from pynicotine.pluginsystem import BasePlugin


class Plugin(BasePlugin):
    settings = {"inbox": ""}
    metasettings = {
        "inbox": {"description": "Private Aftertone inbox (copy from Sources settings)", "type": "file", "chooser": "folder"}
    }

    def download_finished_notification(self, _user, _virtual_path, real_path):
        configured = self.settings["inbox"]
        if not configured:
            return
        inbox = Path(configured)
        if not inbox.is_absolute() or inbox.is_symlink():
            return
        partial = None
        try:
            metadata = inbox.stat()
            if not inbox.is_dir():
                return
            if os.name == "posix" and (metadata.st_uid != os.getuid() or stat.S_IMODE(metadata.st_mode) & 0o077):
                return
            path = Path(real_path).resolve(strict=True)
            payload = json.dumps({"version": 1, "kind": "completed", "path": str(path)})
            encoded = payload.encode("utf-8")
            if len(encoded) > 8192:
                return
            key = uuid4().hex
            partial = inbox / f"{key}.part"
            fd = os.open(partial, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "wb") as message:
                message.write(encoded)
            partial.replace(inbox / f"{key}.json")
        except OSError:
            self.log("Could not notify the configured inbox. Folder monitoring can still recognize the download.")
        finally:
            if partial is not None:
                try:
                    partial.unlink(missing_ok=True)
                except OSError:
                    pass
