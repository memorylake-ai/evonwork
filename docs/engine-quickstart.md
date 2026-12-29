# EvonWork local API for Apple silicon

This development package pairs the EvonWork API gateway with the approved EvonMaxInfer LTS and MemoryLake-Agent-IQ1. It requires a supported Apple silicon Mac with at least 16 GiB of unified memory. Allow 20.16 GiB of free SSD space for both weight files plus space for the software and temporary files.

## First launch

Extract the package and open Terminal in its folder. Install [uv](https://docs.astral.sh/uv/getting-started/installation/) for the standalone launcher. Provision the locked dependencies and model while connected. The signed desktop app includes its own interpreter.

```sh
./evoninfer selftest
./evoninfer doctor
./evoninfer models fetch --workers 4
HF_HUB_OFFLINE=1 ./evoninfer serve
```

The download command uses the signed weight set selected by the approved engine. Run it again after an interruption to resume. The default model folder is `~/.evoninfer/models/evon-weights/iq1-research-v1`. A previously selected library may change that location. Check the path and remaining download size with `./evoninfer doctor`.

## Verify on this Mac

Wait for the ready message. The default API address is `http://127.0.0.1:18767/v1`. In another terminal in the same folder run `./evoninfer doctor --live` to test a streamed response and a graded tool round trip. Press Control-C in the server terminal to stop it.

In the desktop app use **Server → Profiles** to prepare the model. Use **Server → Settings → Access** to issue a separate key for each local API client. Keep keys private. Once provisioned, local generation works offline. Browser tools that visit external sites still need network access.
