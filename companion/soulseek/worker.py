# SPDX-License-Identifier: GPL-3.0-or-later
"""Aftertone's private stdio adapter for the Nicotine+ 3.4 core."""

import hashlib
import json
import os
from pathlib import Path
from queue import Empty, Full, Queue
import shutil
import subprocess
import sys
from threading import Thread
import time

VERSION = 1
MAX_LINE = 1024 * 1024
MAX_RESULTS = 6000
AUDIO = {".flac", ".alac", ".wav", ".mp3", ".m4a", ".ogg", ".aiff", ".opus", ".aac"}

# The only writer on the original stdout is the IPC protocol. Upstream diagnostic
# output is discarded, including from child processes used for share scanning.
wire = os.fdopen(os.dup(sys.stdout.fileno()), "w", encoding="utf-8")
with open(os.devnull, "w", encoding="utf-8") as sink:
    os.dup2(sink.fileno(), sys.stdout.fileno())
    os.dup2(sink.fileno(), sys.stderr.fileno())
os.umask(0o077)


def send(request_id, *, data=None, error=None):
    reply = {"v": VERSION, "id": request_id, "data": data, "error": error}
    wire.write(json.dumps(reply, ensure_ascii=True, allow_nan=False) + "\n")
    wire.flush()


def text(body, field, length=240, default=""):
    value = body.get(field, default)
    if not isinstance(value, str) or len(value) > length or any(ord(c) < 32 for c in value):
        raise ValueError(f"Invalid {field}")
    return value


def file_key(user, path):
    return hashlib.sha256((user + "\0" + path).encode("utf-8", "replace")).hexdigest()[:32]


class Bridge:
    def __init__(self, directory, default_download):
        from pynicotine import __version__, core
        from pynicotine.config import config
        from pynicotine.events import events
        from pynicotine.i18n import apply_translations
        from pynicotine.search import SearchMode
        from pynicotine.slskmessages import UserStatus
        from pynicotine.transfers import TransferStatus

        if not __version__.startswith("3.4."):
            raise RuntimeError("Aftertone requires the Nicotine+ 3.4 client core")
        apply_translations()
        self.version = __version__
        self.core, self.config, self.events = core, config, events
        self.search_mode, self.user_status, self.transfer_status = SearchMode, UserStatus, TransferStatus
        self.directory = directory
        self.default_download = default_download
        self.jobs_path = directory / "aftertone-transfers.json"
        self.jobs = {}
        if self.jobs_path.is_file() and self.jobs_path.stat().st_size <= 8 * MAX_LINE:
            self.jobs = json.loads(self.jobs_path.read_text(encoding="utf-8"))
        self.state, self.problem, self.secret = "disconnected", None, ""
        self.token = None
        self.capturing = False
        self.generation = 0
        self.rows, self.sources = [], {}
        self.wish_rows, self.wish_sources = [], {}
        self.peer_sources = {}
        self.port_status = None
        self.peer, self.peer_files, self.peer_status = None, [], ""
        self.messages, self.rooms = [], set()
        self.shutting_down = False
        self.connection_deadline = None

        fresh = not (directory / "nicotine.conf").exists()
        config.set_config_file(str(directory / "nicotine.conf"))
        config.set_data_folder(str(directory / "runtime"))
        # Load the full peer client. Its interactive CLI is the sole component
        # omitted, because stdin is owned by the IPC reader.
        components = {
            "error_handler", "signal_handler", "portmapper", "network_thread",
            "shares", "users", "notifications", "network_filter", "now_playing",
            "statistics", "port_checker", "update_checker", "search", "downloads",
            "uploads", "interests", "userbrowse", "userinfo", "buddies",
            "chatrooms", "privatechat", "pluginhandler",
        }
        core.init_components(enabled_components=components)
        config.sections["server"]["passw"] = ""
        config.sections["server"]["auto_connect_startup"] = False
        transfers = config.sections["transfers"]
        if fresh:
            transfers["downloaddir"] = str(default_download)
            config.sections["server"]["portrange"] = (42344, 42344)
        transfers["afterfinish"] = transfers["afterfolder"] = ""
        # Listen for actual upstream events, after upstream handlers have accepted
        # and filtered them.
        for name, callback in (
            ("server-login", self.login), ("server-disconnect", self.disconnected),
            ("file-search-response", self.results), ("shared-file-list-response", self.browse_received),
            ("shared-file-list-failed", self.browse_failed), ("message-user", self.private_message),
            ("say-chat-room", self.room_message), ("add-search", self.capture_token),
            ("check-port-status", self.port_checked),
        ):
            events.connect(name, callback)
        # Core.connect constructs a credential-bearing protocol message synchronously.
        # Retain the secret only in memory and restore the config before other hooks run.
        connect = type(core).connect

        def connect_with_secret(instance):
            if not self.secret or self.shutting_down:
                return
            server = config.sections["server"]
            server["passw"] = self.secret
            try:
                connect(instance)
            finally:
                server["passw"] = ""

        type(core).connect = connect_with_secret
        hook = type(core.pluginhandler).download_finished_notification

        def completion(handler, user, virtual_path, real_path):
            self.completed(user, virtual_path, real_path)
            return hook(handler, user, virtual_path, real_path)

        type(core.pluginhandler).download_finished_notification = completion
        core.start()
        config.write_configuration()

    def save_jobs(self):
        tmp = self.jobs_path.with_suffix(".tmp")
        with tmp.open("w", encoding="utf-8") as file:
            json.dump(self.jobs, file, ensure_ascii=True)
            file.flush()
            os.fsync(file.fileno())
        os.replace(tmp, self.jobs_path)

    def login(self, msg):
        self.connection_deadline = None
        if msg.success:
            self.state, self.problem = "connected", None
        else:
            reason = str(msg.rejection_reason or "")
            self.state, self.problem = "failed", "Soulseek rejected the login."
            if "pass" in reason.lower():
                self.problem = "Soulseek rejected the password. Check your account details."
            elif "user" in reason.lower():
                self.problem = "Soulseek rejected the username. Check your account details."
            self.secret = ""

    def disconnected(self, msg):
        if self.state in {"failed", "disconnected"} or self.shutting_down:
            return
        if self.secret and not msg.manual_disconnect:
            self.state = "reconnecting"
            self.connection_deadline = time.monotonic() + 90
        else:
            self.state = "disconnected"

    def capture_token(self, token, _search, _switch):
        if self.capturing:
            self.token = token

    def clear_search(self):
        if self.token is not None:
            self.core.search.remove_search(self.token)
        self.token = None
        self.generation += 1
        self.rows.clear()
        self.sources.clear()

    def make_source(self, user, file, slots=None, speed=None, queue=None):
        if not isinstance(user, str) or len(user) > 128 or len(file.path) > 1500:
            return None
        name = file.path.replace("\\", "/").rsplit("/", 1)[-1]
        ext = Path(name).suffix.lower()
        if ext not in AUDIO or not (0 < file.size <= 2 * 1024**3):
            return None
        identifier = file_key(user, file.path)
        data = {"id": identifier, "peer": user, "path": file.path, "name": name, "format": ext[1:].upper(),
                "size": file.size, "slots": slots, "speed": speed, "queue": queue,
                "duration": file.attributes.length, "bitrate": file.attributes.bitrate,
                "rate": file.attributes.sample_rate, "depth": file.attributes.bit_depth}
        return identifier, data

    def results(self, msg):
        request = self.core.search.searches.get(msg.token)
        if msg.token == self.token:
            rows, sources, maximum = self.rows, self.sources, MAX_RESULTS
        elif request and request.mode == self.search_mode.WISHLIST:
            rows, sources, maximum = self.wish_rows, self.wish_sources, 180
        else:
            return
        for file in msg.public_files:
            if len(rows) >= maximum:
                break
            source = self.make_source(msg.username, file, msg.slot_available, msg.upload_speed, msg.num_queued_uploads)
            if source and source[0] not in sources:
                sources[source[0]] = file
                rows.append(source[1])

    def port_checked(self, port, reachable):
        self.port_status = ("Open" if reachable is True else "Closed" if reachable is False else "Unknown")

    def browse_received(self, msg):
        if msg.username != self.peer:
            return
        self.peer_status = "received"
        for share in msg.public_folders:
            folder, files = share
            for file in files:
                if len(self.peer_files) >= 300:
                    return
                filename = file.path
                # Browse shares carry base filenames. Downloads need a full peer path.
                from dataclasses import replace
                file = replace(file, path=folder + "\\" + filename)
                source = self.make_source(msg.username, file)
                if source:
                    self.peer_sources[source[0]] = file
                    self.peer_files.append(source[1])

    def browse_failed(self, user, *_args):
        if self.peer == user:
            self.peer_status = "Peer is offline or did not provide a share list"

    def private_message(self, msg, **_kwargs):
        self.add_message("private", msg.username, msg.message)

    def room_message(self, msg, **_kwargs):
        self.add_message(str(msg.room_name), msg.username, msg.message)

    def add_message(self, room, user, body):
        self.messages.append({"room": room, "peer": str(user)[:128], "body": str(body)[:1000]})
        del self.messages[:-100]

    def completed(self, user, virtual_path, real_path):
        job = self.jobs.get(file_key(user, virtual_path))
        if job is None:
            return
        try:
            path = Path(real_path).resolve(strict=True)
            if path.parent != Path(job["folder"]).resolve(strict=True) or not path.is_file():
                return
            job["complete"] = str(path)
            self.save_jobs()
        except OSError:
            job["error"] = "The completed file could not be recorded"

    def transfer_row(self, transfer, job=None):
        status = str(transfer.status or "Waiting") if transfer else "Unavailable"
        job = job or {}
        row = {"id": file_key(transfer.username, transfer.virtual_path), "peer": transfer.username,
               "name": transfer.virtual_path.replace("\\", "/").rsplit("/", 1)[-1],
               "status": status, "bytes": max(0, int(transfer.current_byte_offset or 0)),
               "size": max(0, transfer.size), "speed": max(0, int(transfer.speed or 0)),
               "eta": transfer.time_left or None, "position": transfer.queue_position or None} if transfer else dict(job["row"])
        row.update(indexed=job.get("indexed"), complete=bool(job.get("complete")), error=job.get("error"))
        return row

    def lookup_transfer(self, identifier, upload=False):
        manager = self.core.uploads if upload else self.core.downloads
        job = self.jobs.get(identifier)
        if job and not upload:
            item = manager.transfers.get(job["peer"] + job["path"])
            if item:
                return manager, item
        for transfer in manager.transfers.values():
            if file_key(transfer.username, transfer.virtual_path) == identifier:
                return manager, transfer
        raise ValueError("Transfer is no longer in this session")

    def check_connection(self):
        if self.connection_deadline is not None and time.monotonic() > self.connection_deadline:
            self.state, self.problem = "failed", "Soulseek did not respond. Check your connection and retry."
            self.secret = ""
            self.connection_deadline = None
            self.core.disconnect()

    def vault(self, username, action, password=""):
        binary = shutil.which("secret-tool") if sys.platform.startswith("linux") else None
        if not binary:
            return None
        attrs = ["application", "local.aftertone.music", "service", "Soulseek", "username", username]
        args = [binary, action, "--label=Aftertone Soulseek", *attrs] if action == "store" else [binary, action, *attrs]
        try:
            return subprocess.run(args, input=password, capture_output=True, text=True, timeout=12, check=True).stdout.rstrip("\n")
        except (OSError, subprocess.SubprocessError):
            return None

    def handle(self, op, body):
        core, config = self.core, self.config
        limits = config.sections["transfers"]
        if op == "snapshot":
            offset = body.get("offset", 0)
            generation = body.get("generation", 0)
            if type(offset) is not int or offset < 0 or generation != self.generation:
                offset = 0
            downloads = {file_key(t.username, t.virtual_path): t for t in core.downloads.transfers.values()}
            return {"core": self.version, "state": self.state, "problem": self.problem,
                    "username": config.sections["server"]["login"], "port": core.users.public_port,
                    "configured_port": config.sections["server"]["portrange"][0],
                    "privileges": core.users.privileges_left, "port_status": self.port_status,
                    "shares": [path for group in core.shares.get_shared_folders() for _, path in group],
                    "directory": limits["downloaddir"], "upload_limit": limits["uploadlimit"] if limits["use_upload_speed_limit"] == "primary" else 0,
                    "download_limit": limits["downloadlimit"] if limits["use_download_speed_limit"] == "primary" else 0,
                    "generation": self.generation, "next": min(offset + 120, len(self.rows)),
                    "total": len(self.rows), "results": self.rows[offset:offset + 120],
                    "transfers": [self.transfer_row(downloads.get(identifier), job) for identifier, job in list(self.jobs.items())[-100:]],
                    "uploads": [self.transfer_row(transfer) for transfer in list(core.uploads.transfers.values())[-100:]],
                    "peer": self.peer, "peer_status": self.peer_status, "peer_files": self.peer_files,
                    "messages": self.messages, "rooms": sorted(self.rooms),
                    "wishes": list(core.search.wishlist), "wish_files": self.wish_rows,
                    "blocked": config.sections["server"]["banlist"], "ignored": config.sections["server"]["ignorelist"]}
        if op == "connect":
            if self.state in {"connected", "connecting", "authenticating", "reconnecting"}:
                raise ValueError("Disconnect the current session before signing in again")
            user, secret = text(body, "username", 64).strip(), text(body, "password", 512)
            if not user:
                raise ValueError("Enter your Soulseek username")
            if not secret:
                secret = self.secret if user == config.sections["server"]["login"] else ""
                if not secret:
                    secret = self.vault(user, "lookup") or ""
            if not secret:
                raise ValueError("Enter your Soulseek password in this window")
            warning = None
            if body.get("remember") is True and self.vault(user, "store", secret) is None:
                warning = "The system keyring was unavailable. The password is held for this session only."
            elif body.get("remember") is False:
                self.vault(user, "clear")
            config.sections["server"]["login"] = user
            config.write_configuration()
            self.secret = secret
            self.state, self.problem = "connecting", None
            self.connection_deadline = time.monotonic() + 30
            core.connect()
            self.state = "authenticating"
            return {"warning": warning}
        if op == "disconnect":
            self.state, self.problem = "disconnected", None
            self.connection_deadline = None
            self.clear_search()
            core.disconnect()
            return {}
        if op == "reconnect":
            if not self.secret:
                raise ValueError("Sign in again to reconnect")
            self.state, self.problem = "reconnecting", None
            self.connection_deadline = time.monotonic() + 45
            core.reconnect()
            return {}
        if op == "cancel_search":
            self.clear_search()
            return {"generation": self.generation}
        if op == "configure":
            for key in ("upload", "download"):
                value = body.get(key)
                if type(value) is not int or not 0 <= value <= 1_000_000:
                    raise ValueError("Limits must be between 0 and 1,000,000 KiB/s")
            for key in ("upload", "download"):
                limits[key + "limit"] = body[key]
                limits[f"use_{key}_speed_limit"] = "primary" if body[key] else "unlimited"
            port = body.get("port")
            if port is not None:
                if type(port) is not int or not 1024 <= port <= 65535:
                    raise ValueError("Enter a listening port from 1024 to 65535")
                config.sections["server"]["portrange"] = (port, port)
            core.uploads.update_transfer_limits()
            core.downloads.update_transfer_limits()
            config.write_configuration()
            return {}
        if op in {"directory", "share", "unshare"}:
            path = Path(text(body, "path", 4000)).resolve(strict=True)
            if not path.is_dir() or path == Path.home() or path == self.directory or self.directory in path.parents or path == Path(path.anchor):
                raise ValueError("Choose a dedicated directory")
            if op == "directory":
                limits["downloaddir"] = str(path)
            else:
                if op == "share" and not core.shares.add_share(str(path)):
                    raise ValueError("Cannot share this directory")
                if op == "unshare":
                    core.shares.remove_share(str(path))
                core.shares.rescan_shares()
            config.write_configuration()
            return {}
        if op == "completed":
            for job in self.jobs.values():
                if job.get("complete") or job.get("error"):
                    continue
                transfer = core.downloads.transfers.get(job["peer"] + job["path"])
                if transfer and transfer.status == self.transfer_status.FINISHED:
                    path, exists = core.downloads.get_complete_download_file_path(
                        job["peer"], job["path"], transfer.size, job["folder"])
                    if exists:
                        self.completed(job["peer"], job["path"], path)
            return [{"id": identifier, "path": job["complete"], "folder": job["folder"], "managed": job["managed"]}
                    for identifier, job in self.jobs.items() if job.get("complete") and "indexed" not in job and not job.get("error")][:20]
        if op == "ack":
            identifier = text(body, "id", 32)
            if identifier in self.jobs:
                job = self.jobs[identifier]
                job["indexed"] = body.get("file")
                if job["indexed"] is None:
                    job["error"] = "The completed recording could not be verified and indexed"
                self.save_jobs()
            return {}
        if op in {"cancel", "retry", "remove", "cancel_upload", "retry_upload", "remove_upload"}:
            manager, transfer = self.lookup_transfer(text(body, "id", 32), op.endswith("_upload"))
            if op == "cancel":
                manager.abort_downloads({transfer: None})
            elif op == "retry":
                manager.retry_download(transfer)
            elif op == "remove":
                manager.clear_downloads([transfer])
                self.jobs.pop(file_key(transfer.username, transfer.virtual_path), None)
                self.save_jobs()
            elif op == "cancel_upload":
                manager.abort_uploads({transfer: None})
            elif op == "retry_upload":
                manager.retry_upload(transfer)
            else:
                manager.clear_uploads([transfer])
            return {}
        if op == "shutdown":
            self.shutting_down = True
            return {}
        if self.state != "connected":
            raise ValueError("Connect to Soulseek first")
        if op == "search":
            query = text(body, "query").strip()
            peer = text(body, "peer", 64).strip()
            if not query:
                raise ValueError("Enter a search phrase")
            self.clear_search()
            self.capturing = True
            try:
                core.search.do_search(query, self.search_mode.USER if peer else self.search_mode.GLOBAL,
                                      users=[peer] if peer else None, switch_page=False)
            finally:
                self.capturing = False
            return {"generation": self.generation}
        if op == "download":
            if body.get("authorized") is not True:
                raise ValueError("Confirm you have permission to download this file")
            identifier = text(body, "id", 32)
            if identifier in self.jobs:
                raise ValueError("This source is already in Downloads")
            if len(self.jobs) >= 4000:
                raise ValueError("Remove old transfers before adding more")
            row = next((row for row in (*self.rows, *self.peer_files, *self.wish_rows) if row["id"] == identifier), None)
            file = self.sources.get(identifier) or self.peer_sources.get(identifier) or self.wish_sources.get(identifier)
            if not row or not file:
                raise ValueError("This result expired. Search again.")
            folder = Path(limits["downloaddir"]).resolve(strict=True)
            if not folder.is_dir() or min(shutil.disk_usage(folder).free, shutil.disk_usage(self.directory).free) < file.size:
                raise ValueError("The download or staging directory has insufficient space")
            if folder == self.default_download:
                budget = body.get("managed_budget")
                reserved = sum(job["row"]["size"] for job in self.jobs.values()
                               if job["managed"] and "indexed" not in job and not job.get("error"))
                if type(budget) is not int or file.size + reserved > budget:
                    raise ValueError("Managed storage is full. Remove old transfers or choose a permanent download folder.")
            transfer_key = row["peer"] + file.path
            if transfer_key in core.downloads.transfers:
                raise ValueError("This peer file is already queued")
            self.jobs[identifier] = {"peer": row["peer"], "path": file.path, "folder": str(folder),
                                     "managed": folder == self.default_download,
                                     "row": {"id": identifier, "peer": row["peer"], "name": row["name"], "status": "Preparing", "bytes": 0,
                                             "size": file.size, "speed": 0, "eta": None, "position": None}}
            self.save_jobs()
            core.downloads.enqueue_download(row["peer"], file.path, folder_path=str(folder), size=file.size, file_attributes=file.attributes)
            return {"id": identifier}
        if op == "browse":
            self.peer = text(body, "peer", 64)
            self.peer_files, self.peer_status = [], "Waiting for peer"
            self.peer_sources.clear()
            core.userbrowse.browse_user(self.peer, new_request=True, switch_page=False)
            return {}
        if op == "message":
            core.privatechat.send_message(text(body, "peer", 64), text(body, "message", 1000))
            return {}
        if op in {"join", "leave", "room_message"}:
            room = text(body, "room", 64).strip()
            if not room:
                raise ValueError("Enter a room name")
            if op == "join":
                core.chatrooms.show_room(room, switch_page=False)
                self.rooms.add(room)
            elif op == "leave":
                core.chatrooms.remove_room(room)
                self.rooms.discard(room)
            elif room in self.rooms:
                core.chatrooms.send_message(room, text(body, "message", 1000))
            return {}
        if op in {"wishlist_add", "wishlist_remove"}:
            query = text(body, "query")
            if not query:
                raise ValueError("Enter a wishlist phrase")
            (core.search.add_wish if op == "wishlist_add" else core.search.remove_wish)(query)
            return {}
        if op in {"ban", "unban", "ignore", "unignore"}:
            handlers = {"ban": core.network_filter.ban_user, "unban": core.network_filter.unban_user,
                        "ignore": core.network_filter.ignore_user, "unignore": core.network_filter.unignore_user}
            handlers[op](text(body, "peer", 64))
            config.write_configuration()
            return {}
        if op == "check_port":
            if not core.users.public_port:
                raise ValueError("No listening port is available")
            self.port_status = "Checking"
            core.port_checker.check_status(core.users.public_port)
            return {}
        if op == "privileges":
            core.users.request_check_privileges()
            return {}
        raise ValueError("Unsupported Soulseek operation")


def receive(inbox):
    pending = bytearray()
    try:
        while chunk := os.read(0, 8192):
            pending.extend(chunk)
            while (end := pending.find(b"\n")) >= 0:
                if end > MAX_LINE:
                    return
                inbox.put(json.loads(pending[:end]), timeout=2)
                del pending[:end + 1]
            if len(pending) > MAX_LINE:
                break
    except (OSError, ValueError, Full):
        pass
    finally:
        inbox.put(None)


def main():
    source, root, destination = sys.argv[1:]
    if source:
        sys.path.insert(0, source)
    directory, destination = Path(root), Path(destination).resolve(strict=True)
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    try:
        bridge = Bridge(directory, destination)
    except (ImportError, RuntimeError, OSError, AttributeError, ValueError) as exc:
        send(0, error=f"Nicotine+ core initialization failed ({type(exc).__name__}). Install a compatible Nicotine+ 3.4 source runtime.")
        return
    send(0, data={"core": bridge.version})
    inbox = Queue(maxsize=32)
    Thread(target=receive, args=(inbox,), daemon=True).start()
    try:
        while not bridge.shutting_down:
            try:
                request = inbox.get(timeout=0.035)
            except Empty:
                bridge.events.process_thread_events()
                bridge.check_connection()
                continue
            if request is None:
                break
            identifier = request.get("id", 0) if isinstance(request, dict) else 0
            try:
                if set(request) != {"v", "id", "op", "body"} or request["v"] != VERSION or not isinstance(request["body"], dict):
                    raise ValueError("Invalid Soulseek IPC request")
                send(identifier, data=bridge.handle(request["op"], request["body"]))
            except ValueError as exc:
                send(identifier, error=str(exc))
            except (AttributeError, KeyError, TypeError, RuntimeError, OSError) as exc:
                send(identifier, error=f"Soulseek operation failed ({type(exc).__name__})")
            bridge.events.process_thread_events()
            bridge.check_connection()
    finally:
        bridge.shutting_down = True
        bridge.secret = ""
        bridge.core.quit()
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline and bridge.events.process_thread_events():
            time.sleep(0.035)


if __name__ == "__main__":
    main()
