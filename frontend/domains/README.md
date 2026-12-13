# Custom domains per install

One file per icp-cli environment, named `<environment>.txt`, with one bare host
name per line (like `books.example.com`). The frontend build turns it into that
install's `/.well-known/ic-domains` and adds `https://<host>` to its Internet
Identity alternative origins (`frontend/scripts/ii-origins.mjs`, #252). No file
means no custom domain. See docs/hosting-runbook.md, "Custom domain".
