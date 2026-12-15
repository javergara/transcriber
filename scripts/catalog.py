#!/usr/bin/env python3
"""Writes crates/engine/assets/catalog.json: the models offered, from transcribe.cpp's own catalog, each file pinned
to a revision of its Hugging Face repository and its SHA-256. Also the table in docs/modelos.md. Run it again after
updating transcribe-cpp. With --docs, only the table is written, from the catalog as it is."""
import json
import pathlib
import sys
import urllib.request

ENGINE = "v0.6.0"  # the same as the transcribe-cpp crate
CATALOG = f"https://raw.githubusercontent.com/handy-computer/transcribe.cpp/{ENGINE}/catalog"
# in the order shown; name, and what it's for
MODELS = {
    "cohere-transcribe-2.0-nano": ("Cohere Transcribe 2 Nano", "Ligero, con tiempos exactos por palabra", "Light, with exact word times"),
    "cohere-transcribe-2.0": ("Cohere Transcribe 2", "Preciso, con tiempos exactos por palabra", "Accurate, with exact word times"),
    "parakeet-ultra": ("Parakeet Ultra", "Muy rápido y preciso en idiomas europeos", "Very fast, and accurate in European languages"),
    "whisper-large-v3": ("Whisper large-v3", "El más preciso en español, con 100 idiomas", "The most accurate in Spanish, with 100 languages"),
    "whisper-large-v3-turbo": ("Whisper large-v3 turbo", "Casi como large-v3, el doble de rápido", "Close to large-v3, twice as fast"),
    "parakeet-tdt-0.6b-v3": ("Parakeet TDT v3", "Muy rápido, para idiomas europeos", "Very fast, for European languages"),
    "qwen3-asr-1.7b": ("Qwen3-ASR 1.7B", "Bueno en chino y otros 29 idiomas", "Good in Chinese and 29 other languages"),
    "qwen3-asr-0.6b": ("Qwen3-ASR 0.6B", "La versión pequeña de Qwen3-ASR", "The small version of Qwen3-ASR"),
    "nemotron-3.5-asr-streaming-0.6b": ("Nemotron 3.5 ASR", "Rápido, con 28 idiomas", "Fast, with 28 languages"),
    "canary-1b-v2": ("Canary 1B v2", "Rápido y preciso en idiomas europeos", "Fast and accurate in European languages"),
    "voxtral-mini-3b-2507": ("Voxtral Mini 3B", "Grande, para 8 idiomas", "Large, for 8 languages"),
    "whisper-small": ("Whisper small", "Pequeño, con 99 idiomas", "Small, with 99 languages"),
    "parakeet-tdt-0.6b-v2": ("Parakeet TDT v2", "Muy rápido, solo inglés", "Very fast, English only"),
    "moonshine-base": ("Moonshine Base", "Diminuto, solo inglés", "Tiny, English only"),
}
QUANTS = ("Q8_0", "Q4_K_M")


def get(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return json.load(r)


ROOT = pathlib.Path(__file__).parent.parent
JSON = ROOT / "crates/engine/assets/catalog.json"
TIMES = {"word": "Exactos", "token": "Por fragmentos", "segment": "Por frase", "none": "Aproximados"}


def document(catalog):
    """Puts the catalog's table in the documentation, between its marks."""
    def size(b):
        return f"{b / 1e9:.2f} GB".replace(".", ",") if b >= 1e9 else f"{b / 1e6:.0f} MB"
    rows = ["| Modelo | Para qué | Idiomas | Tiempos | Error en español | Q8 | Q4 | Licencia |", "|---|---|---|---|---|---|---|---|"]
    for m in catalog:
        sizes = {f["quant"]: size(f["bytes"]) for f in m["files"]}
        error = "—" if m["error_es"] is None else f"{m['error_es']:.2f} %".replace(".", ",")
        languages = len({code.split("-")[0] for code in m["languages"]})
        rows.append(f"| {m['name']} | {m['about']['es']} | {languages} | {TIMES[m['times']]} | {error} "
                    f"| {sizes.get('Q8_0', '—')} | {sizes.get('Q4_K_M', '—')} | {m['license']} |")
    path = ROOT / "docs/modelos.md"
    before, rest = path.read_text().split("<!-- catálogo -->\n", 1)
    _, after = rest.split("<!-- /catálogo -->", 1)
    path.write_text(before + "<!-- catálogo -->\n" + "\n".join(rows) + "\n<!-- /catálogo -->" + after)


def main():
    if "--docs" in sys.argv:
        return document(json.loads(JSON.read_text()))
    out = []
    for variant, (name, es, en) in MODELS.items():
        d = get(f"{CATALOG}/{variant}.json")
        repo = d["published_repo"]
        hub = get(f"https://huggingface.co/api/models/{repo}?blobs=true")
        blobs = {s["rfilename"]: s for s in hub["siblings"] if s.get("lfs")}
        files = []
        for f in d["downloads"]:
            if f["quant"] in QUANTS:
                blob = blobs[f["filename"]]
                if blob["size"] != f["size_bytes"]:
                    print("skipped, changed since the engine was checked with it:", f["filename"])
                    continue
                files.append({"quant": f["quant"], "file": f["filename"], "bytes": blob["size"], "sha256": blob["lfs"]["sha256"]})
        if not files:
            continue
        files.sort(key=lambda f: QUANTS.index(f["quant"]))
        caps = d["capabilities"]
        times = caps["timestamps"].get("granularities") or []
        error = [b["err_pct"] for b in d.get("accuracy_benchmarks", [])
                 if (b["dataset"], b.get("language"), b["quant"]) == ("fleurs", "es", "Q8_0")]
        speed = [b["xrt_compute"] for b in d.get("speed_benchmarks", [])
                 if (b["machine"], b["backend"], b["quant"], b["sample"]) == ("m4-max", "metal", "Q8_0", "dots")]
        out.append({
            "id": variant, "name": name, "about": {"es": es, "en": en}, "repo": repo, "revision": hub["sha"],
            "license": d["license"]["display"], "languages": d["languages"],
            "detects": caps["lang_detect"]["supported"],
            "times": next((t for t in ("word", "token", "segment") if t in times), "none"),
            "clean": d["family"] == "cohere_v2" or variant.startswith("cohere-transcribe-2"),
            "error_es": error[0] if error else None, "speed": round(speed[0]) if speed else None, "files": files,
        })
        print(variant, out[-1]["times"], out[-1]["detects"], out[-1]["error_es"], out[-1]["speed"], [f["quant"] for f in files])
    JSON.write_text(json.dumps(out, ensure_ascii=False, indent=1) + "\n")
    document(out)


main()
