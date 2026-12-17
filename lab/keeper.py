"""Single-window adapter for a provisioned, isolated chatlog-keeper reader."""

import logging
import os
from pathlib import Path
import sys
from types import SimpleNamespace

ROOTS = {"wechat": Path("/source/xwechat_files"), "qq": Path("/source/.config/QQ")}


def read_scope(api, app, request, writer, cancellation):
    """Use the pinned page readers without the CLI's default reader factory."""
    if (app not in ROOTS or request.source != app or len(request.scopes) != 1
            or not request.scopes[0].account_id or cancellation()):
        raise ValueError("invalid scope")
    scope = request.scopes[0]
    if app == "wechat":
        factory = api.wechat_db.WeChatDBReader
        read = api._wechat_message_stream_scope
    else:
        factory = api.qq_db.QQDBReader
        read = api._qq_message_stream_scope
    reader = factory(data_root=ROOTS[app], account_id=scope.account_id,
                     allow_live_key_extract=False)
    writer.emit("ready", source=app, scope_count=1, page_size=request.page_size)
    writer.emit("scope_begin", scope_index=0)
    pages, records = read(reader, request=request, scope=scope, scope_index=0,
                          writer=writer, cancellation=cancellation, totals=api._MessageStreamTotals())
    writer.emit("scope_end", scope_index=0, page_count=pages, record_count=records)
    writer.emit("complete", scope_count=1, page_count=pages, record_count=records)


def main():
    if len(sys.argv) != 4 or sys.argv[1] not in ROOTS or sys.stdin.isatty() or sys.stdout.isatty():
        return 1
    app, since, until = sys.argv[1:]
    # The reader's private home and the client volume are independent mounts.
    # Never fall back to a developer's home or an implicit client directory.
    home = Path("/provider")
    root = ROOTS[app]
    if os.environ.get("HOME") != str(home) or not home.is_mount() or not Path("/source").is_mount():
        return 2
    for directory in (home, root):
        if (directory.resolve(strict=True) != directory or not directory.is_dir()
                or not os.statvfs(directory).f_flag & os.ST_RDONLY):
            return 2
    logging.disable(logging.CRITICAL)
    from chatlog_keeper import cli, receive

    def run(request, writer, cancellation):
        read_scope(cli, app, request, writer, cancellation)

    # A single private request enters on stdin. Only the upstream receive
    # formatter can publish the window, after the final checkpoint.
    args = SimpleNamespace(cmd="receive", request_file=["-"], data_root=None,
                           since=[since], until=[until], **dict.fromkeys(receive.SCOPE))
    return 0 if receive.run(args, run) == 0 else 2


if __name__ == "__main__":
    try:
        result = main()
    except Exception:
        result = 2
    if result:
        print("BLOCKED local reader unavailable", file=sys.stderr)
    sys.exit(result)
