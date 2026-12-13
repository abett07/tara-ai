"""python3 -m tara_cloud.healthd  (see health.main)"""
import sys

from .health import main

if __name__ == "__main__":
    sys.exit(main())
