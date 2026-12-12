# Seven pictures requested from desktop chat

The typed request was “pull up seven pictures of bunnies”. This was a real search of Wikimedia Commons from the Windows desktop application. The test approved only the matching public query through the native prompt in its own freshly launched process. The native dialog is outside the recorded WebView.

Seven independent workers shared one search. A single-use target selection in the app released each thumbnail fetch. The app decoded the pictures, rejected duplicates, re-encoded the previews, saved them in a fresh workspace and checked the bytes on disk. The workers did not take over the system pointer. The explicit search command did not invoke any model. Each of the seven photographs was inspected visually for this example.

The 23 signed records cover one search, seven selections, seven fetches, seven file checks and one finish. A software Ed25519 identity protected by Windows DPAPI signed the chain. This demonstrates consistency with the signed records. It cannot authenticate a remote service, measure rendering speed, prove physical clicks or certify that a search result answers the question.

## Photograph credits

The following Wikimedia Commons thumbnails were resized as needed, re-encoded as JPEG and displayed in cropped cards. Each photograph, including its preview and any cropped reproduction, retains the license linked below. The source link leads to the original work and attribution history. The code license covers none of these photographs.

| File | Title and original | Author | License |
| --- | --- | --- | --- |
| 01.jpg | [Bunny in a small zoo 2](https://commons.wikimedia.org/wiki/File:Bunny_in_a_small_zoo_2.jpg) | Горбунова М.С. | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |
| 02.jpg | [Rabbit bunny](https://commons.wikimedia.org/wiki/File:Rabbit_bunny.jpg) | பிருந்தா சுப்ரமணி | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |
| 03.jpg | [Bunny rabbit at Alligator Bay, Beauvoir, France](https://commons.wikimedia.org/wiki/File:Bunny_rabbit_at_Alligator_Bay,_Beauvoir,_France.jpg) | William Warby | [CC BY 2.0](https://creativecommons.org/licenses/by/2.0/) |
| 04.jpg | [Bunny in a basket](https://commons.wikimedia.org/wiki/File:Bunny_in_a_basket.jpg) | Catlover1133 | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| 05.jpg | [Lapin blanc](https://commons.wikimedia.org/wiki/File:Lapin_blanc.jpg) | Fabien1309 | [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/) |
| 06.jpg | [Coconut the rabbit 07](https://commons.wikimedia.org/wiki/File:Coconut_the_rabbit_07.jpg) | KittensMittens2 | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |
| 07.jpg | [Holly the rabbit 07](https://commons.wikimedia.org/wiki/File:Holly_the_rabbit_07.jpg) | KittensMittens2 | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |

## Independent verification

Check the SHA-256 of `pin.json` against `9ef0d4c200b6c833fc1ce870627b85ae26615cd16a9080dc5806592a4991074c` as supplied separately. Use its anchor rather than trusting a key obtained solely from the run. Check that the run anchor matches that independent value. From the repository root run

```sh
python -B eval/receipt_verifier/verify.py eval/desktop_examples/gallery22/run/receipts.jsonl --anchor eval/desktop_examples/gallery22/run/anchor.json --nonce 0de06211169bade9cf206d2d2b9beb7f34ff2ed7247157204eb1831e8a47a3d1 --gallery eval/desktop_examples/gallery22/run --plan-sha256 b3decbc30af872c7d313c3c3c3d52b242c0e3766b40706c581a8b4dc10c5bc55 --candidates-sha256 9fa1dc0a913ec0c4063d4e000c80aeb2ec3eb8a80a4bc1f6a8aba30eb40d23bb
```
