"""Runs `reset-bell --check` while the system's proxy setting points here, and expects every tracker to
be read through this proxy. For throwaway CI machines only: it changes the network settings.
    python tests/proxy.py PROGRAM"""
import select
import socket
import subprocess
import sys
import threading

asked = set()
# Announcements may contain emoji, which Windows cannot print by default.
sys.stdout.reconfigure(encoding="utf-8")


def serve(client):
    head = b""
    while b"\r\n\r\n" not in head:
        head += client.recv(4096)
    method, address, _ = head.split(b"\r\n", 1)[0].decode().split(" ")
    assert method == "CONNECT", head
    host, port = address.rsplit(":", 1)
    asked.add(host)
    server = socket.create_connection((host, int(port)), 10)
    client.sendall(b"HTTP/1.1 200 OK\r\n\r\n")
    while True:
        for ready in select.select([client, server], [], [])[0]:
            data = ready.recv(65536)
            if not data:
                return
            (server if ready is client else client).sendall(data)


def accept(listener):
    while True:
        threading.Thread(target=serve, args=(listener.accept()[0],), daemon=True).start()


def set_windows_proxy(value):
    import winreg

    path = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings"
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, path) as key:
        winreg.SetValueEx(key, "ProxyServer", 0, winreg.REG_SZ, value or "")
        winreg.SetValueEx(key, "ProxyEnable", 0, winreg.REG_DWORD, 1 if value else 0)


def set_mac_proxy(value):
    services = subprocess.run(["networksetup", "-listallnetworkservices"], capture_output=True, text=True)
    for service in services.stdout.splitlines()[1:]:
        if value:
            command = ["-setsecurewebproxy", service, *value.split(":")]
        else:
            command = ["-setsecurewebproxystate", service, "off"]
        subprocess.run(["sudo", "networksetup", *command], check=True)


listener = socket.create_server(("127.0.0.1", 0))
threading.Thread(target=accept, args=(listener,), daemon=True).start()
set_proxy = set_windows_proxy if sys.platform == "win32" else set_mac_proxy
set_proxy(f"127.0.0.1:{listener.getsockname()[1]}")
try:
    output = subprocess.run([sys.argv[1], "--check"], capture_output=True, text=True, encoding="utf-8")
finally:
    set_proxy(None)
print(output.stdout, output.stderr)
print("read through the proxy:", sorted(asked))
# Other programs on the machine may use the proxy too.
trackers = {"quotareset.dev", "antireset.au", "allresets.com", "si-reset.com", "claude-resets.com"}
sys.exit(output.returncode or not trackers <= set(asked))
