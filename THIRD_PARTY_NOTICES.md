# Third-party notices

Original pi-rpc code and documentation are licensed under [Apache-2.0](LICENSE). The wire-compatible implementation follows Pi's published protocol. Protocol examples, fixture shapes and descriptive material informed by Pi retain the following upstream notice. Pi source code and executable distributions are not vendored in this package. See the [provenance review](docs/provenance.md) for the inventory and scope.

## Reviewed Pi 1.1.0–1.5.2

Reviewed sources: Pi 1.1.0 at [abe508e1b89912adde45528136c3221eb69acdd7](https://github.com/earendil-works/pi/tree/abe508e1b89912adde45528136c3221eb69acdd7), Pi 1.2.0 at [06a466935536f8c9bcacb2d5efc0fc021be1bdff](https://github.com/earendil-works/pi/tree/06a466935536f8c9bcacb2d5efc0fc021be1bdff), Pi 1.3.0 at [71023aec1546d6d677a65669c5665c0927ce0dd0](https://github.com/earendil-works/pi/tree/71023aec1546d6d677a65669c5665c0927ce0dd0), and Pi 1.4.0 at [4a080252f06caf63a525d7873c5d94d3c23887e0](https://github.com/earendil-works/pi/tree/4a080252f06caf63a525d7873c5d94d3c23887e0). Pi 1.5.0 is reviewed at [f9a26365568127461c47a07a37dcb42c140a3ac5](https://github.com/earendil-works/pi/tree/f9a26365568127461c47a07a37dcb42c140a3ac5). Pi 1.5.1 is reviewed at [dd30101cfc5b0609411dd80b6f93adbc14db14cf](https://github.com/earendil-works/pi/tree/dd30101cfc5b0609411dd80b6f93adbc14db14cf), and Pi 1.5.2 at [b4afdddf44e059c67ccf5097e5317d913521b470](https://github.com/earendil-works/pi/tree/b4afdddf44e059c67ccf5097e5317d913521b470). All seven reviewed releases contain identical license bytes. Historical review does not extend 0.3 connection admission below 1.3.0. The historical notice is in the pinned [upstream LICENSE](https://github.com/earendil-works/pi/blob/b4afdddf44e059c67ccf5097e5317d913521b470/LICENSE).

```text
MIT License

Copyright (c) 2025 Mario Zechner

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Reviewed Pi 1.6.0–1.8.0

See [compatibility](docs/compatibility.md#pi-160180-source-review) for the pinned revisions. The [Pi 1.8.0 LICENSE](https://github.com/earendil-works/pi/blob/867444aa64f64a5dd69efe74a620530fa5fd37ea/LICENSE) has the same permission terms with the following copyright notice.

```text
MIT License

Copyright (c) 2026 Earendil Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
## Pi-Bolt input-tracking reference

The unpublished opt-in extension follows the Coder-Sang/Pi-Bolt bolt-v1.2.1 [fixed wire contract](https://github.com/Coder-Sang/Pi-Bolt/tree/23d01fa7449729b47bde039f0095f5f6732fb55e), based on Pi 1.5.2, and retains the reviewed [bolt-v1.1.1 contract](https://github.com/Coder-Sang/Pi-Bolt/tree/7193587994d2fee4b62a213c1f14d82acb832d5c), based on Pi 1.5.0. The Rust implementation and tests are project-authored; no fork executable or implementation source is vendored. The fork adds OpenSec's copyright notice; its fixed [LICENSE](https://github.com/Coder-Sang/Pi-Bolt/blob/23d01fa7449729b47bde039f0095f5f6732fb55e/LICENSE) is byte-identical at both references and retained below. Version-output recognition in 0.3.1 remains a separate official Pi-Bolt formatter reference.

```text
MIT License

Copyright (c) 2025 Mario Zechner
Copyright (c) 2026 OpenSec (Pi-Bolt)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
