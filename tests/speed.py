"""Start the ISO on one core and 2 GB, log in, and run speed_guest.py inside. The numbers depend on the host, so compare them only with each other."""
import argparse, sys, time
from pathlib import Path
from vm import VM

p = argparse.ArgumentParser()
p.add_argument("--iso", required=True)
p.add_argument("--out", required=True)
a = p.parse_args()
PASSWORD = "speed test 26"
vm = VM(a.out, "bios", 2048, iso=a.iso)
try:
    print("login screen after", vm.boot_watch()[0], "s"); vm.wait_agent(); time.sleep(1)
    vm.type(PASSWORD); vm.keys("ret"); vm.type(PASSWORD); vm.keys("ret")
    if not vm.until(lambda: vm.running("breteus-shell"), 40): sys.exit("no desktop")
    vm.run("cat > /tmp/speed_guest.py", stdin=(Path(__file__).parent / "speed_guest.py").read_text())
    print(vm.user(f'python3 /tmp/speed_guest.py "{PASSWORD}"', timeout=300)[1])
    vm.shot("end")
finally:
    vm.close()
