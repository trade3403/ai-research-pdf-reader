#!/usr/bin/env python3
"""Test-only exact gate for three bounded native Indic joint samples."""
import argparse
import ctypes as C
import hashlib
import json
from pathlib import Path
from harfbuzz_gpos_reference import HB

TEXTS = ("र्क्ति", "र्क्क्ति", "र्स्ति")

def shape(hb, data, text):
    blob = hb.blob_create(data, len(data), 0, None, None)
    face = hb.face_create(blob, 0)
    font = hb.font_create(face)
    buf = hb.buffer_create()
    try:
        upem = hb.face_get_upem(face)
        if not upem:
            raise RuntimeError("invalid UPEM")
        hb.ot_font_set_funcs(font)
        hb.font_set_scale(font, upem, upem)
        raw = text.encode("utf-8")
        hb.buffer_add_utf8(buf, raw, len(raw), 0, len(raw))
        hb.buffer_set_direction(buf, 4)
        hb.buffer_set_script(buf, hb.script_from_string(b"Deva", -1))
        hb.buffer_set_language(buf, hb.language_from_string(b"und", -1))
        shapers = (C.c_char_p * 2)(b"ot", None)
        if not hb.shape_full(font, buf, None, 0, shapers):
            raise RuntimeError("Indic OT shaper failed")
        ni, np = C.c_uint(), C.c_uint()
        infos = hb.buffer_get_glyph_infos(buf, C.byref(ni))
        pos = hb.buffer_get_glyph_positions(buf, C.byref(np))
        if ni.value != np.value or not ni.value:
            raise RuntimeError("invalid HB output")
        ids, clusters, advances, origins = [], [], [], []
        x = y = 0
        for i in range(ni.value):
            g, p = infos[i], pos[i]
            ids.append(g.codepoint)
            clusters.append(g.cluster)
            advances.append([p.x_advance, p.y_advance])
            origins.append([x+p.x_offset, y+p.y_offset])
            x += p.x_advance
            y += p.y_advance
        return dict(ids=ids, byte_clusters=clusters, advances=advances,
                    origins=origins, upem=upem)
    finally:
        hb.buffer_destroy(buf)
        hb.font_destroy(font)
        hb.face_destroy(face)
        hb.blob_destroy(blob)

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--input", required=True, type=Path)
    p.add_argument("--report", required=True, type=Path)
    p.add_argument("--font", type=Path, default=Path("core/tests/fixtures/notosansdevanagari/NotoSansDevanagari[wdth,wght].ttf"))
    p.add_argument("--combined", action="store_true", help="Trace-enabled dist/abvm/blwm combined native output")
    a = p.parse_args()
    hb = HB()
    data = a.font.read_bytes()
    report = dict(harfbuzz=hb.version_string().decode(), sha256=hashlib.sha256(data).hexdigest(),
                  scope=("default Deva OT vs traced rphf/half/pres/abvs/dist/abvm/blwm" if a.combined else "default Deva OT vs bounded rphf/half/pres/abvs/dist") + "; exact gate for three retained samples", rows=[])
    lines = a.input.read_text(encoding="utf-8").splitlines()
    if len(lines) != len(TEXTS):
        raise RuntimeError("RWCore row count")
    for line, expected in zip(lines, TEXTS):
        text, ids, widths, origins, sources = line.split("\t")
        if text != expected:
            raise RuntimeError("RWCore row identity")
        ids = list(map(int, ids.split(",")))
        widths = [[int(v), 0] for v in widths.split(",")]
        origins = [list(map(int, v.split(":"))) for v in origins.split(",")]
        sources = [list(map(int, v.split(","))) for v in sources.split(";")]
        if not (len(ids) == len(widths) == len(origins) == len(sources)) or sorted(s for group in sources for s in group) != list(range(len(text))):
            raise RuntimeError("RWCore provenance dimensions")
        ref = shape(hb, data, text)
        same = ids == ref["ids"]
        row = dict(text=text, rwcore=dict(ids=ids, advances=widths, origins=origins, scalar_sources=sources),
                   reference=ref, same_ids=same,
                   same_advances=same and widths==ref["advances"],
                   same_origins=same and origins==ref["origins"])
        if same:
            row["max_advance_error"] = max(abs(x-y) for a,b in zip(widths,ref["advances"]) for x,y in zip(a,b))
            row["max_origin_error"] = max(abs(x-y) for a,b in zip(origins,ref["origins"]) for x,y in zip(a,b))
        report["rows"].append(row)
        print("INDIC_EXTERNAL", json.dumps(row, ensure_ascii=False), flush=True)
    report["cases"] = len(report["rows"])
    report["exact"] = sum(r["same_ids"] and r["same_advances"] and r["same_origins"] for r in report["rows"])
    a.report.parent.mkdir(parents=True, exist_ok=True)
    a.report.write_text(json.dumps(report, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    if report["exact"] != len(TEXTS):
        raise SystemExit("Indic joint exact gate failed")

if __name__ == "__main__":
    main()
