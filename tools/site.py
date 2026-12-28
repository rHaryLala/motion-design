"""Sert un dossier comme GitHub sert les versions publiées, par morceaux : pour essayer une mise à jour sans rien publier.

python3 -I tools/site.py <dossier> <port>, puis lancer le logiciel avec MOTION_DESIGN_ESSAI=http://127.0.0.1:<port>
"""
import http.server
import os
import re
import sys

root, port = os.path.abspath(sys.argv[1]), int(sys.argv[2])


class Site(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        path = os.path.normpath(root + self.path)
        if not path.startswith(root + os.sep) or not os.path.isfile(path):
            self.send_response(404)
            self.send_header("Content-Length", "0")
            return self.end_headers()
        with open(path, "rb") as f:
            body = f.read()
        part = re.fullmatch(r"bytes=(\d+)-(\d+)", self.headers.get("Range", ""))
        if part:
            body = body[int(part[1]) : int(part[2]) + 1]
        self.send_response(206 if part else 200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


http.server.ThreadingHTTPServer(("127.0.0.1", port), Site).serve_forever()
