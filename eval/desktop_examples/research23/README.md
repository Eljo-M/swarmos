# Signed research export from the Windows desktop

A consented search in the desktop app for “urban heat island” returned index records from Crossref and OpenAlex. The session selected 30 distinct DOI records with indexed abstracts. The three local renderers produced a PDF, an editable slide deck and an Excel workbook. The private full package passed the separate offline checker including its projected source rows and file digests.

This public fixture retains the signed index and export logs, public locators and output hashes. It excludes abstract text, the corresponding plan, the documents and the full provider responses. A verifier must report **complete false** when checking these commitments alone. The exposed DOI labels in a redacted index cannot be authenticated without their matching approved fields. The signing key is a software identity. These records do not certify the truth of a study, approval by a particular person or ownership of hardware.

The pin was captured from both live receipt views and the reviewed plan before writing. Its SHA-256 is `3a14cbce4cd62c1df6614c2c8bd39165076ed3138e6f5c56767285284175077a`. Compare it to an independent copy before trusting the result.

Run from the repository root with the existing verifier dependencies.

```sh
python -B eval/desktop_examples/check_research.py eval/desktop_examples/research23/commitments eval/desktop_examples/research23/pin.json --source-proof eval/desktop_examples/research23/source-proof --commitments-only
```

For an original bundle, provide the full run directory and an independently captured pin. Omit `--commitments-only` so the checker requires all three files and the approved plan.
