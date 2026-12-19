from pathlib import Path
import subprocess

message = Path("message.txt").read_text(encoding="utf-8").strip()
subprocess.run(["figlet", "-f", "standard", message], check=True)
