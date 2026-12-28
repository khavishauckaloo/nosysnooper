#!/usr/bin/env python3
"""Writes target/coverage/coverage.json for the README badge: lines run by the
tests, over the Rust service and tools and the desktop screens together."""
import json

rust = json.load(open("target/coverage/rust.json"))["data"][0]["totals"]["lines"]
ui = json.load(open("apps/desktop/coverage/coverage-summary.json"))["total"]["lines"]
percent = 100 * (rust["covered"] + ui["covered"]) / (rust["count"] + ui["total"])
colour = "brightgreen" if percent >= 90 else "green" if percent >= 80 else "yellowgreen" if percent >= 70 else "yellow"
with open("target/coverage/coverage.json", "w") as f:
    json.dump({"schemaVersion": 1, "label": "coverage", "message": f"{percent:.1f}%", "color": colour}, f)
print(f"Rust {100 * rust['covered'] / rust['count']:.1f}%, screens {100 * ui['covered'] / ui['total']:.1f}%, together {percent:.1f}% of lines")
