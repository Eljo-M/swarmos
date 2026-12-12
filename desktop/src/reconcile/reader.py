# SPDX-License-Identifier: MIT
"""One file from stdin. Return only bounded typed fields. No paths, remote entities or Office."""
import csv
import hashlib
import io
import json
import os
import re
import resource
import signal
import stat
import subprocess
import sys
import tempfile
import zipfile
from xml.etree import ElementTree as ET

def require(check):
    if not check:
        raise ValueError()

def limits():
    for what, limit in [(resource.RLIMIT_AS, 384 << 20), (resource.RLIMIT_FSIZE, 2 << 20),
                        (resource.RLIMIT_CPU, 6), (resource.RLIMIT_CORE, 0),
                        (resource.RLIMIT_NOFILE, 48), (resource.RLIMIT_NPROC, 64)]:
        resource.setrlimit(what, (limit, limit))
    signal.alarm(10)
    require(os.getuid() != 0 and sys.flags.isolated and sys.flags.no_site)
    require(not any(os.path.exists(x) for x in ('/bin/sh', '/mnt/c', '/home/swarm', '/run/WSL', '/etc/passwd')))
    with open('/proc/net/dev', encoding='ascii') as f:
        require([r.split(':')[0].strip() for r in f.readlines()[2:]] == ['lo'])

def command(args, data):
    # Regular tmpfs-backed descriptors keep native output within RLIMIT_FSIZE.
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as err:
        p = subprocess.run(args, input=data, stdout=output, stderr=err, timeout=4, check=True)
        require(0 < output.tell() <= 256 * 1024 and err.tell() == 0)
        output.seek(0)
        return output.read().decode('utf-8')

def pdf(data):
    require(data.startswith(b'%PDF-') and data.rstrip().endswith(b'%%EOF'))
    meta = command(['/usr/bin/pdfinfo', '-'], data)
    def field(key):
        value, = re.findall('^' + key + r':[ \t]*(.*)$', meta, re.M)
        return value.strip()
    count = int(field('Pages'))
    require(1 <= count <= 32 and field('Encrypted') == 'no')
    require(field('JavaScript') == 'no' and field('Form') == 'none')
    # Extraction is a text projection. A PDF can include hidden or ambiguous text.
    content = command(['/usr/bin/pdftotext', '-layout', '-enc', 'UTF-8', '-eol', 'unix', '-', '-'], data)
    pages = content.split('\f')
    require(pages[-1] == '' and len(pages) == count + 1)
    rows = []
    for p, page in enumerate(pages[:-1], 1):
        records = [(i, line.split()) for i, line in enumerate(page.split('\n'), 1) if line.strip()]
        require(len(records) >= 2 and header(records[0][1]))
        for i, fields in records[1:]:
            rows.append((f'P{p}:L{i}', fields, False))
    return rows

def header(fields):
    return [x.strip().lower() for x in fields] == ['reference', 'amount']

def csv_rows(data, comma):
    text = data.decode('utf-8-sig')
    require(all(c.isprintable() or c in '\r\n' for c in text))
    records = csv.reader(io.StringIO(text, newline=''), delimiter=';' if comma else ',', strict=True)
    require(header(next(records)) and records.line_num == 1)
    rows = []
    for i, fields in enumerate(records, 2):
        require(i <= 501 and records.line_num == i)
        rows.append((f'R{i}', fields, False))
    return rows

MAIN = '{http://schemas.openxmlformats.org/spreadsheetml/2006/main}'
REL = '{http://schemas.openxmlformats.org/package/2006/relationships}'
OFFICE = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
ALLOWED = {'[Content_Types].xml', '_rels/.rels', 'docProps/app.xml', 'docProps/core.xml',
           'xl/workbook.xml', 'xl/_rels/workbook.xml.rels', 'xl/worksheets/sheet1.xml',
           'xl/styles.xml', 'xl/theme/theme1.xml', 'xl/sharedStrings.xml'}

def xml(raw):
    # Decode once, refuse all DTDs, declarations other than the XML prolog,
    # entity definitions, comments and processing instructions before Expat.
    text = raw.decode('utf-8-sig')
    require('\x00' not in text and '<!' not in text and len(raw) <= 2 << 20)
    if text.startswith('<?xml '):
        prolog, sep, text = text.partition('?>')
        require(sep and len(prolog) <= 160 and '<' not in prolog[1:])
    require('<?' not in text)
    doc = ET.fromstring(text)
    stack = [(doc, 0)]
    nodes = 0
    while stack:
        node, depth = stack.pop()
        nodes += 1
        require(nodes <= 18000 and depth < 32 and len(node.attrib) <= 96)
        stack.extend((child, depth + 1) for child in node)
    return doc

def parts(data):
    require(data.startswith(b'PK\x03\x04'))
    names = {}
    with zipfile.ZipFile(io.BytesIO(data), 'r') as archive:
        items = archive.infolist()
        require(1 <= len(items) <= len(ALLOWED) and not archive.comment)
        require(sum(i.file_size for i in items) <= 6 << 20)
        for i in items:
            name = i.filename
            require(name in ALLOWED and name not in names and i.orig_filename == name)
            require(i.compress_type in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED) and not i.flag_bits & 1)
            require(0 < i.file_size <= min(2 << 20, 200 * i.compress_size))
            require(not stat.S_ISLNK(i.external_attr >> 16))
            with archive.open(i) as file:
                raw = file.read(i.file_size + 1)
            require(len(raw) == i.file_size)
            names[name] = xml(raw)
    return names

def relationships(root, name, target):
    require(root.tag == REL + 'Relationships')
    results = {}
    for rel in root:
        require(rel.tag == REL + 'Relationship' and rel.get('TargetMode', 'Internal') == 'Internal')
        route, key = rel.attrib['Target'], rel.attrib['Id']
        require(key not in results and re.fullmatch(r'/?[A-Za-z0-9._/\-]+',route))
        require('..' not in route and '//' not in route)
        results[key] = (rel.attrib['Type'], route)
    found, = [k for k,(t,v) in results.items() if t == OFFICE + '/' + name and v in target]
    return found

def one(node, name):
    value, = node.findall(MAIN + name)
    return value

def simple_text(node):
    field = one(node, 't')
    require(len(node) == 1 and not len(field) and field.text is not None)
    return field.text

def formats(docs):
    # A style index of zero still references the workbook's first cell XF.
    # Never guess a date serial is money. Refuse custom formats, non-default
    # base styles and built-ins that hide cents or scale displayed numbers.
    styles = docs.get('xl/styles.xml')
    if styles is None:
        return [0]
    require(styles.tag == MAIN+'styleSheet')
    defaults = styles.find(MAIN+'cellStyleXfs')
    if defaults is not None:
        require(len(defaults) and defaults[0].get('numFmtId','0') == '0')
    for n in styles.iter(MAIN+'numFmt'):
        require(int(n.attrib['numFmtId']) >= 164)
    xfs = one(styles,'cellXfs')
    require(1 <= len(xfs) <= 512)
    types = []
    for xf in xfs:
        require(xf.tag == MAIN+'xf')
        code = xf.get('numFmtId','0')
        types.append(int(code) if code in ('0','2','4') and xf.get('xfId','0')=='0' else None)
    return types

def xlsx(data):
    docs = parts(data)
    relationships(docs['_rels/.rels'], 'officeDocument', ('xl/workbook.xml', '/xl/workbook.xml'))
    key = relationships(docs['xl/_rels/workbook.xml.rels'], 'worksheet',
                        ('worksheets/sheet1.xml', '/xl/worksheets/sheet1.xml'))
    ct = '{http://schemas.openxmlformats.org/package/2006/content-types}'
    types = docs['[Content_Types].xml']
    require(types.tag == ct+'Types')
    for item in types:
        require('macro' not in item.attrib['ContentType'].lower())
    for part, kind in [('workbook.xml','sheet.main'), ('worksheets/sheet1.xml','worksheet')]:
        value, = [i.attrib['ContentType'] for i in types if i.get('PartName') == '/xl/' + part]
        require(value == 'application/vnd.openxmlformats-officedocument.spreadsheetml.' + kind + '+xml')
    book = docs['xl/workbook.xml']
    require(book.tag == MAIN+'workbook' and next(book.iter(MAIN+'definedName'),None) is None)
    sheets = one(book,'sheets')
    sheet = one(sheets,'sheet')
    require(len(sheets) == 1 and sheet.get('state','visible') == 'visible' and sheet.get('{'+OFFICE+'}id') == key)
    data = docs['xl/worksheets/sheet1.xml']
    require(data.tag == MAIN+'worksheet')
    style_formats = formats(docs)
    for el in data.iter():
        require(el.tag not in {MAIN + n for n in ('mergeCells','f','hyperlinks','autoFilter','drawing','oleObjects','controls',
                                                 'conditionalFormatting','dataValidations','sheetProtection')})
        require(el.get('hidden','0') in ('0','false') and el.get('zeroHeight','0') in ('0','false'))
        for k in ('ht','width','defaultRowHeight','defaultColWidth'):
            require(0 < float(el.get(k,'1')) < 10000)
        if el.tag in (MAIN+'col', MAIN+'row'):
            require(el.get('style','0') == el.get('s','0') == '0')
    strings = docs.get('xl/sharedStrings.xml')
    if strings is not None:
        require(strings.tag == MAIN+'sst' and len(strings) <= 1002)
        strings = [simple_text(si) for si in strings]
    records = one(data,'sheetData')
    require(2 <= len(records) <= 501)
    rows = []
    for index, row in enumerate(records,1):
        require(row.tag == MAIN+'row' and row.get('r') == str(index) and len(row) == 2)
        values = []
        for col, cell in zip('AB',row):
            require(cell.tag == MAIN+'c' and cell.get('r') == col + str(index) and len(cell)==1)
            kind = cell.get('t','n')
            if kind == 'inlineStr':
                value = simple_text(one(cell,'is'))
            else:
                value = one(cell,'v').text
                require(value and kind in ('n','s'))
                if kind == 's':
                    require(strings and re.fullmatch('[0-9]{1,4}',value))
                    value = strings[int(value)]
                else:
                    # Numeric Excel dates, percentages and custom display formats
                    # can disguise the underlying value. Require General or text.
                    style = cell.get('s','0')
                    require(re.fullmatch(r'[0-9]{1,3}',style))
                    fmt = style_formats[int(style)]
                    require(fmt in (0,2,4) and (col == 'B' or (fmt == 0 and re.fullmatch('[0-9]{1,15}',value))))
            values.append(value)
        if index == 1:
            require(header(values))
        else:
            rows.append((f'A{index}:B{index}', values, kind == 'n'))
    return rows

def main():
    limits()
    kind, decimal = sys.argv[1:]
    require(decimal in ('dot','comma') and kind in ('csv','xlsx','pdf'))
    data = sys.stdin.buffer.read((4 << 20)+1)
    require(0 < len(data) <= 4 << 20)
    parsed = csv_rows(data, decimal == 'comma') if kind == 'csv' else xlsx(data) if kind == 'xlsx' else pdf(data)
    require(1 <= len(parsed) <= 500)
    rows = []
    for at, fields, numeric in parsed:
        reference, amount = [x.strip(' ') for x in fields]
        require(re.fullmatch(r'[a-zA-Z0-9][a-zA-Z0-9._-]{0,47}',reference))
        require(re.fullmatch(r'[-(]?[0-9]{1,13}(?:[.,][0-9]{1,2})?\)?',amount))
        rows.append(dict(at=at, reference=reference, amount=amount, numeric=numeric))
    print(json.dumps({'digest':hashlib.sha256(data).hexdigest(),'rows':rows},separators=(',',':')))

try:
    main()
except Exception:
    sys.exit(2)
