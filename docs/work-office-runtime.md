# Offline Office libraries in the Mac client

The desktop build stages eight pinned wheels for the CPython 3.12 runtime already on Work’s tool path. The wheel set supports reading and writing DOCX, XLSX and PPTX files. It does not include a package installer. Work’s prompt, tool list, permissions and inference settings stay unchanged.

The connected packaging step downloads the files in `scripts/office-wheels.json` from the Python package index file host, verifying the SHA-256 of each cached or downloaded archive. Retain original wheel metadata and notices. Skip standalone installer scripts. The installer’s existing recursive signing pass covers the native extensions and refreshes their manifest entries. Before and after signing, run the installed interpreter with an isolated, empty home and deny network access. Write and reopen all three formats and check values, Unicode and the exact set of resulting files. After installation the same check is available through `bundle_office.verify_office` with the path to the app’s `Contents/Resources/local-engine/python` directory.

## Why this is a separate check

On 1 January 2027 UTC the signed Build 32 control (SHA-256 `42878f854a1e3013ae7d9f83bc3fbdd7a0deac6383c00f7f6bb809a9de484d98`) ran 14 local tasks once each from the native Work UI on a 96 GiB M2 Max. The Standard profile used a 65,536-token window, one slot and a 12 GiB engine limit. Only three tasks passed the complete grading rules. Eight workspaces had extra entries, including four virtual environments, two library directories and two cases with Python scripts. Three other replies failed their output format. The median turn took 43.426 seconds, excluding launch.

We opened all eight generated files in the corresponding Microsoft applications after checking the exact bytes and creating read-only copies. Seven passed the separate content checks. The generated presentation included the correct revenue and an extra quantity. These findings do not change the original grades.

For the next signed candidate repeat the complete 14-task run. Compare strict grades, workspace contents, dependency installation attempts, elapsed time, tool counts and final file contents. Reject unexpected files. Never remove extra entries to improve a score. The library checks alone cannot establish whether the model uses the packaged interpreter or obeys an exact response format.
