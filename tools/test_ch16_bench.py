import re, sys
from pathlib import Path
text = Path(sys.argv[1]).read_text()
samples = re.findall(r"FORKBENCH round=(\d+) forks=32 elapsed_ms=(\d+) copy_ms=(\d+) bytes=262144 checksum=(\d+)", text)
assert len(samples) == 5, 'need five complete measured batches'
assert [int(s[0]) for s in samples] == list(range(5))
assert all(int(s[1]) > 0 and int(s[2]) >= 8 and int(s[3]) == 32640 for s in samples), "copy batch too short for 1ms clock"
assert 'FORKBENCH_BAD' not in text
