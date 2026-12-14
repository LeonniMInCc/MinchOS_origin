import re
import sys
from pathlib import Path
text = Path(sys.argv[1]).read_text()
samples = re.findall(r"FORK_TIME ticks=(\d+)", text)
assert samples, "missing measured fork duration"
assert all(int(x) >= 0 for x in samples), "negative duration"
# Individual millisecond samples may legitimately be zero.
