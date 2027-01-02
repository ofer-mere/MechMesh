#!/usr/bin/env python3
"""Makes directions-gps.csv: where the GPS satellites stand, by another program and other orbits than ours.

    python3 tools/data/directions.py <gp.csv> > tools/data/directions-gps.csv

<gp.csv> holds the orbits of CelesTrak (https://celestrak.org/NORAD/elements/gp.php?GROUP=gps-ops&FORMAT=csv). The
policy https://celestrak.org/usage-policy.php asks to fetch them once and only when needed. The
program Skyfield (MIT licence, from PyPI) turns them into directions. Our own sky has no part in this.
"""

import csv
import hashlib
import sys

import sgp4
import skyfield
from skyfield.api import EarthSatellite, load, wgs84

# Latitude, longitude in degrees, height in metres. Chosen to cover the Earth.
PLACES = {"equator": (0, 0, 0), "north": (65, 25, 100), "middle": (47, 8, 500), "south": (-34, 151, 20), "dateline": (20, -179.5, 0)}
HOURS = (1, 7, 13, 19)
DAY = (2027, 1, 1)


def main(path):
    with open(path, "rb") as file:
        content = file.read()
    time = load.timescale(builtin=True)
    rows = csv.DictReader(content.decode().splitlines())
    satellites = sorted((row["OBJECT_NAME"].split("PRN ")[1].rstrip(")"), row["EPOCH"], EarthSatellite.from_omm(time, row)) for row in rows)
    print("# Directions of the GPS satellites above the horizon, without refraction: elevation and azimuth in degrees.")
    print(f"# Made by tools/data/directions.py with Skyfield {skyfield.__version__}, sgp4 {sgp4.__version__}.")
    print("# Orbits: CelesTrak, group gps-ops, fetched on 2 January 2027 at 18:47 UTC,")
    print(f"# SHA-256 {hashlib.sha256(content).hexdigest()}.")
    print(f"# Their reference times lie between {min(s[1] for s in satellites)[:16]} and {max(s[1] for s in satellites)[:16]} UTC.")
    print("# A comparison judges the median (at most 0.005 deg) and 95 % of the readings (within 0.012 deg), never one reading.")
    print("place,latitude,longitude,height_m,utc,satellite,elevation,azimuth")
    for name, (latitude, longitude, height) in PLACES.items():
        for hour in HOURS:
            moment = time.utc(*DAY, hour)
            for number, _, satellite in satellites:
                elevation, azimuth, _ = (satellite - wgs84.latlon(latitude, longitude, height)).at(moment).altaz()
                if elevation.degrees > 0:
                    print(f"{name},{latitude},{longitude},{height},{'%04d-%02d-%02d' % DAY}T{hour:02}:00:00Z,G{number},{elevation.degrees:.4f},{azimuth.degrees:.4f}")


if __name__ == "__main__":
    main(sys.argv[1])
