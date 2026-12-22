# A registry that has one image, `a/base:1`, made as it starts: for a test, behind the wall, on the loopback there.
# In the folder it is given: `version` is what the image's own file /version says, `how` what it answers in place of the
# image (a status, `hang` for no answer at all, `stall` for one that never gets to the layers), `asked` what it was
# asked for. `up` is there once it listens.
import hashlib, http.server, io, json, os, sys, tarfile, time

folder = sys.argv[1]
version, how = (open(os.path.join(folder, name), "rb").read() for name in ("version", "how"))
blobs = {}


def blob(kind, data):
    digest = "sha256:" + hashlib.sha256(data).hexdigest()
    blobs[digest] = (kind, data)
    return {"mediaType": kind, "digest": digest, "size": len(data)}


def described(kind, what):
    return blob("application/vnd.oci.image." + kind + ".v1+json", json.dumps(what).encode())


tar = io.BytesIO()
with tarfile.open(fileobj=tar, mode="w") as layers:
    file = tarfile.TarInfo("version")
    file.size = len(version)
    layers.addfile(file, io.BytesIO(version))
layer = blob("application/vnd.oci.image.layer.v1.tar", tar.getvalue())
here = {"architecture": {"x86_64": "amd64", "aarch64": "arm64"}[os.uname().machine], "os": "linux"}
# buildah uses again no layer made on an image that does not say how its own came about.
history = [{"created": "2026-01-01T00:00:00Z", "created_by": "COPY version /"}]
files = {"type": "layers", "diff_ids": [layer["digest"]]}
config = described("config", here | {"created": history[0]["created"], "history": history, "rootfs": files})
manifest = described("manifest", {"schemaVersion": 2, "config": config, "layers": [layer]})
tagged = described("index", {"schemaVersion": 2, "manifests": [manifest | {"platform": here}]})


class Registry(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        with open(os.path.join(folder, "asked"), "a") as asked:
            asked.write(self.path + "\n")
        name = self.path.rsplit("/", 1)[-1]
        if how == b"hang" or (how == b"stall" and name == layer["digest"]):
            time.sleep(600)
        kind, data = blobs.get(tagged["digest"] if name == "1" else name, ("application/json", b"{}"))
        self.send_response(int(how) if how.isdigit() else 200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 5000), Registry)
open(os.path.join(folder, "up"), "w").close()
server.serve_forever()
