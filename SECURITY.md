# Security Policy / 安全策略

## Supported Versions

| Version | Supported |
| ------- | --------- |
| `0.2.x` | ✅ Yes     |
| `0.1.x` | ⚠️ Security fixes only |

## Reporting a Vulnerability

If you discover a security vulnerability in **zhul-simulation** (such as a sandbox escape in the L2 WASM component runtime, malicious `.zsch.json` / `.zpcb.json` / `.obj` parser crash, or IPC command injection in `zs-gui --cli`):

1. **Please do NOT open a public GitHub issue.**
2. Use GitHub's **Private Vulnerability Reporting** ("Security" tab → "Report a vulnerability") on `zhul-lang/zhul-simulation`.
3. Include a minimal reproduction file or steps, affected version, and OS details.

We aim to acknowledge reports within **48 hours** and provide a fix or mitigation plan promptly.
