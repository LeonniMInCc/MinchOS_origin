from pathlib import Path
import sys
text = Path(sys.argv[1]).read_text()
assert 'PERSIST_SAME bytes=64 eof=0 verified=64' in text, 'same-run exact readback missing'
assert 'PERSIST_BAD' not in text
