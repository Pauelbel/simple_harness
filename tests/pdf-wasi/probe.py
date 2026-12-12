"""Linux x86_64 synthetic PDF proof. Run with the adjacent hash-locked host requirements.
Pass the separately downloaded pypdf wheel as the only argument.
"""
import hashlib
import json
from pathlib import Path
import sys
import tempfile

from wasi_python import Grant, run

WHEEL = "pypdf-6.21.4-py3-none-any.whl"
DIGEST = "33e4fb41ca352810eb4e9838aa0d82d6888a5f8bf682f43e99cce5faa666255c"
GUEST = """
import json, os
from pypdf import PdfReader
if os.stat('/selected/input.pdf').st_size > 1024 * 1024:
    raise ValueError('input limit')
reader = PdfReader('/selected/input.pdf', strict=True)
if reader.is_encrypted or len(reader.pages) > 16:
    raise ValueError('unsupported PDF')
for number, page in enumerate(reader.pages, 1):
    text = page.extract_text()
    if len(text) > 8192:
        raise ValueError('page text limit')
    for line in text.splitlines():
        if 'quartz' in line:
            print(json.dumps([number, line[:120]]))
            break
    else:
        continue
    break
"""


def fixture():
    def obj(text):
        objects.append(text.encode('ascii'))
    objects = []
    obj('<< /Type /Catalog /Pages 2 0 R >>')
    obj('<< /Type /Pages /Count 12 /Kids ['+' '.join(f'{4+2*i} 0 R' for i in range(12))+'] >>')
    obj('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>')
    for i in range(12):
        obj(f'<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F1 3 0 R >> >> /Contents {5+2*i} 0 R >>')
        label = 'late quartz sample' if i == 11 else f'unrelated {i}'
        stream = f'BT /F1 12 Tf 15 70 Td ({label}) Tj ET'
        obj(f'<< /Length {len(stream)} >>\nstream\n{stream}\nendstream')
    pdf = bytearray(b'%PDF-1.4\n')
    offsets = []
    for i, data in enumerate(objects, 1):
        offsets.append(len(pdf))
        pdf.extend(f'{i} 0 obj\n'.encode()+data+b'\nendobj\n')
    start = len(pdf)
    pdf.extend(f'xref\n0 {len(objects)+1}\n0000000000 65535 f \n'.encode())
    for offset in offsets:
        pdf.extend(f'{offset:010} 00000 n \n'.encode())
    pdf.extend(f'trailer\n<< /Size {len(objects)+1} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n'.encode())
    return bytes(pdf)


def main():
    wheel = Path(sys.argv[1]).read_bytes()
    if hashlib.sha256(wheel).hexdigest() != DIGEST:
        raise ValueError('unexpected parser wheel')
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        selected, trusted = root/'selected', root/'trusted'
        selected.mkdir()
        trusted.mkdir()
        pdf = fixture()
        (selected/'input.pdf').write_bytes(pdf)
        (trusted/WHEEL).write_bytes(wheel)
        result = run(['-c', GUEST], root=False,
                     grants=[Grant(selected,'/selected'), Grant(trusted,'/trusted')],
                     import_path=['/trusted/'+WHEEL], env={}, fuel=5_000_000_000,
                     deadline_s=20, memory_bytes=384*1024*1024, output_bytes=4096,
                     cache_dir=root/'cache')
        if result.exit_code or result.trapped or any(result.truncated):
            raise RuntimeError((result.exit_code, result.trapped, result.truncated, result.stderr[-1000:]))
        assert json.loads(result.stdout) == [12, 'late quartz sample']
        assert (selected/'input.pdf').read_bytes() == pdf
        print(result.stdout.decode().strip())


if __name__ == '__main__':
    main()
