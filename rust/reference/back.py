"""Compares what the two versions say about a library that the Rust version worked on. See back.sh.

Usage: back.py old <address> <answers>   asks the C# version, and lets it work on the files
       back.py new <address> <answers>         asks the Rust version, and compares
"""
import json
import pathlib
import sys
import time
import urllib.error
import urllib.request

LISTS = ['library', 'history', 'blocklist', 'downloads', 'rootfolders', 'qualityprofile', 'indexers', 'download-clients']
# The C# version measures a folder in more ways, and its first look at it changes what it says.
STATE = {'canMutateFilesystem', 'canPublishNewFiles', 'canReadFilesystem', 'canScanFilesystem', 'storageReason', 'storageState', 'updatedAt'}


session = urllib.request.build_opener(urllib.request.HTTPCookieProcessor())


def ask(address, token=None, body=None, method=None):
    request = urllib.request.Request(address, method=method, data=None if body is None else json.dumps(body).encode())
    request.add_header('Content-Type', 'application/json')
    if token:
        request.add_header('X-XSRF-TOKEN', token)
    try:
        with session.open(request, timeout=60) as answer:
            return answer.status, json.loads(answer.read() or b'null')
    except urllib.error.HTTPError as error:
        return error.code, error.read().decode()[:600]


def differences(old, new, path=''):
    """What both have but say differently. Fields that only one of them has are fine."""
    if isinstance(old, dict) and isinstance(new, dict):
        for name in old.keys() & new.keys() - STATE:
            yield from differences(old[name], new[name], f'{path}/{name}')
    elif isinstance(old, list) and isinstance(new, list):
        if len(old) != len(new):
            yield f'{path}: {len(old)} in the C# version, {len(new)} in the Rust version'
        for place, (one, other) in enumerate(zip(old, new)):
            yield from differences(one, other, f'{path}[{place}]')
    elif old == new or old in (None, '') and new in (None, '') or new == 'REDACTED':
        # The Rust version never shows a key.
        return
    elif isinstance(new, str) and new == f'{old}Z':
        # So that other programs do not take it for local time.
        return
    else:
        yield f'{path}: {old!r} in the C# version, {new!r} in the Rust version'


def main():
    which, base, *rest = sys.argv[1:]
    answers = pathlib.Path(rest[-1])
    if which == 'new':
        found = []
        for name in LISTS:
            status, new = ask(f'{base}/api/v1/{name}')
            found += [f'{name}{line}' for line in differences(json.loads((answers / f'{name}.json').read_text()), new)]
        print('\n'.join(found[:30]))
        sys.exit(1 if found else 0)
    key = ask(f'{base}/api/v1/antiforgery/token')[1]['token']
    failed = False
    # On a real computer the folder is known from before. Here the C# version sees it for the first time.
    for root in ask(f'{base}/api/v1/rootfolders', key)[1]:
        print(root['path'], root['storageState'], root.get('storageDetail'))
        if root.get('confirmationToken'):
            status, said = ask(f"{base}/api/v1/rootfolders/{root['id']}/confirm-current-folder", key, {'confirmationToken': root['confirmationToken'], 'expectedCurrentPath': root['path']})
            print(f'Confirming the folder: {status}')
            if status != 200:
                print(said)
    time.sleep(2)
    for book in ask(f'{base}/api/v1/library', key)[1]:
        if not book.get('fileCount'):
            continue
        for address, body in ((f"library/{book['id']}/rename/preview", {}), (f"library/{book['id']}/scan", {})):
            status, said = ask(f'{base}/api/v1/{address}', key, body, 'POST')
            print(f"{address}: {status} {json.dumps(said)[:300]}")
            failed |= status >= 400
    # Long enough for the scans, which write into the history.
    time.sleep(5)
    for name in LISTS:
        status, old = ask(f'{base}/api/v1/{name}', key)
        if status != 200:
            print(f'{name} answers {status}: {old}')
            failed = True
        (answers / f'{name}.json').write_text(json.dumps(old))
    sys.exit(1 if failed else 0)


main()
