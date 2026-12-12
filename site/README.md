# SwarmOS project site

Open [index.html](index.html) from an extracted source tree. The page uses relative paths to the recorded Observatory, paper and raw results. No build, web server or model is required. The repository link opens GitHub and requires access.

The animated field is an illustration. The comparison controls use measurements from the two JSON reports. To regenerate those values, run `python3 site/extract.py` from the project root. Run `python3 paper/reproduce.py` to check the paired comparisons independently.

The replay opens a recorded demonstration. Playing it does not run a model, start a daemon or change the host workspace. Follow the [project guide](../README.md) to start a local session.
