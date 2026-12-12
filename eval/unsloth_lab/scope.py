# SPDX-License-Identifier: MIT
"""Guard operator-provided QA paths. Never search a user profile for a model."""
import argparse
import ctypes
import os
from pathlib import Path
import stat
import sys

if os.name != 'nt' or sys.version_info < (3,12) or not sys.flags.isolated or not sys.flags.no_site:
    raise SystemExit("The lab needs Windows and Python 3.12+ with -I -B -S.")

def selected(arg):
    if not arg:
        raise ValueError("A local input is required")
    item = Path(arg)
    if str(item).startswith(('\\','/')) or '..' in item.parts:
        raise ValueError("Use a local fixed drive")
    item = item.absolute()
    if len(item.drive) != 2 or ':' in str(item)[2:] or ctypes.windll.kernel32.GetDriveTypeW(item.anchor) != 3:
        raise ValueError("Use a local fixed drive")
    for node in list(item.parents)[::-1] + [item]:
        attrs=node.lstat().st_file_attributes
        if attrs & (0x400 | 0x1000 | 0x40000 | 0x400000):
            raise ValueError("Links and cloud files are unsupported")
    return item

def paths(action):
    cli=argparse.ArgumentParser(description="Offline Studio lab on the dedicated SwarmOS-L2 test guest")
    if action=='trial':
        cli.add_argument('mode',choices=['check','load','test','bridge'])
        cli.add_argument('--model',help='One explicitly reviewed local Qwen 2.5 0.5B Q4_K_M GGUF')
    cli.add_argument('--cache',required=True,help='Existing dedicated directory on a fixed local drive')
    args=cli.parse_args()
    args.cache=selected(args.cache)
    if not args.cache.is_dir() or len(args.cache.parts)<2:
        cli.error("Choose a dedicated local directory")
    if action=='trial':
        if args.mode=='check':
            if args.model is not None:cli.error('Check accepts no model')
        else:
            if not args.model:cli.error('Explicit model selection required')
            args.model=selected(args.model)
            info=args.model.lstat()
            if not stat.S_ISREG(info.st_mode) or info.st_nlink!=1 or args.model.suffix.lower()!='.gguf':
                cli.error("Choose a single regular GGUF file")
    return args
