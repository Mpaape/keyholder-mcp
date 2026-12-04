# Keyholder-themed vault UI

The OpenBao web UI, served through a reverse proxy that gives it the Keyholder
look: black-and-white, line-based, the Keyholder mark in place of the OpenBao
logo, and a Keyholder browser tab (title and favicon). It is **cosmetic**. The
proxy injects one same-origin stylesheet, serves the Keyholder assets under
`/kh/`, and rewrites the tab title and favicon in the page shell; it changes no
behaviour and touches no secret.

```bash
docker compose -f deploy/ui-theme/compose.yml up
# open http://127.0.0.1:8200/ui/  (dev token: root-dev)
```

- `kh/theme.css` restyles the UI through OpenBao's own stable class names.
- `kh/logo.svg`, `kh/mark.svg` are the Keyholder mark; `kh/favicon.svg` is the
  tab icon, tuned to read at 16px. Swap them to rebrand.
- `nginx.conf` proxies OpenBao, injects the stylesheet, and sets the tab title
  and favicon in the UI shell.
- It respects OpenBao's Content-Security-Policy (`style-src`, `img-src`,
  `font-src` all `'self'`): everything is served from the same origin.

The sidebar groups, the login heading and the footer are rendered by OpenBao's
Ember app in the browser, not in the page shell, so a proxy cannot reach those
words: they stay OpenBao's. The theme restyles them; it does not rename them.

For a persistent, TLS vault, run OpenBao from [`deploy/server.hcl`](../server.hcl)
([guide](../../docs/server.md)) and set this proxy's `upstream` to it, or
terminate TLS at the proxy.
