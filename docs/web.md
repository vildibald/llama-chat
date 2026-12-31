# Web search

Models can search the web and read pages, if the operator has set up a search service. They do it on their own when an answer depends on something current or uncertain, or when the user gives an address. The chat shows what was searched, and every page as a link.

Users can switch it off for a conversation, with **web** in the menu **Tools**.

## Search services

The three services are asked in this order. The next one is asked when one fails or finds nothing.

| | 1. Exa in the browser | 2. SearXNG | 3. Exa with a key |
|---|---|---|---|
| What it is | A company with a search engine of its own, asked by the browser of each user | A program on your server that asks Google, DuckDuckGo and others | The same as 1, asked by your server |
| In `compose.yaml` | On | On | Off until you set a key |
| Cost | None, no account | None | Free up to a limit each month |
| Who sees the searches | Exa, with the internet address of the user and the address of your llama-chat | The search engines, all from your server | Exa, together with your account |
| Weakness | Exa does not say how many searches are free, and means them for trying it out | Search engines refuse a server for a while when it asks a lot | Ends when the free credits are used up |

To switch the web off for all, set `EXA_IN_BROWSER=false` and `SEARXNG_URL=` (empty) in `.env`, and run `docker compose up -d`.

### Exa in the browser

The server tells the open page what to search for. The page asks `https://mcp.exa.ai/mcp` and sends back the answer. Exa offers this [without a key](https://exa.ai/docs/reference/exa-mcp) "at a free rate limit", for "trying search and fetch". It can change or end this at any time. It also refuses some proxies and VPNs, and an ad blocker can stop the search. In all these cases SearXNG steps in.

`EXA_IN_BROWSER=false` in `.env` switches it off, so that only SearXNG searches.

### SearXNG

It is a part of [`compose.yaml`](deployment.md), and only llama-chat can reach it. It needs `SEARXNG_SECRET` in `.env`, and `searxng.yml` next to `compose.yaml`. That file takes the [settings of SearXNG](https://docs.searxng.org/admin/settings/). Its version is fixed in `compose.yaml`, and `SEARXNG_VERSION` in `.env` changes it. When searches get worse, a newer one often helps, because search engines change.

Search engines soon refuse a server that asks a lot: in a test, about 60 searches within a few minutes were enough for DuckDuckGo and Google. They answer again after minutes or hours. If only one of the engines still answers, Exa with a key is asked as well.

You can also set `SEARXNG_URL` to a SearXNG of your own. It has to give out JSON: `search.formats` in its `settings.yml` needs `json`.

### Exa with a key

Make an account and a key at [dashboard.exa.ai](https://dashboard.exa.ai/api-keys), and add this to `.env`:

```sh
EXA_API_KEY=…
```

As of January 2027, the free plan has $10 of credits, which are filled up on the first day of each month. A search costs $0.007, so that is about 1,400 searches a month for the whole server. Without credits, Exa refuses searches, and the log says so. See its [prices](https://exa.ai/docs/admin/pricing.md) and what it does with [your data](https://exa.ai/privacy-policy).

### An installation from before version 0.9

Take over from the new files in [`deploy`](../deploy): `searxng.yml`, the section `web` in `config.yaml`, and in `compose.yaml` the variables for the web, the service `searxng` and the network `search`, which `llama-chat` needs, too. Add `SEARXNG_SECRET` to `.env`, made with `openssl rand -hex 32`. An MCP server with the name `web` needs another one.

## What can be read

- Web pages, as text with headings, lists, tables, code and links. Menus and pictures are left out. Also PDFs, if [chat-docs](documents.md) is there, and plain text and JSON.
- **Only addresses that are in the conversation:** in a message or file of the user, in the results of a search, or as a link on a page that was read. A model that knows an address has to search for it first. The reason is in [security.md](security.md#models-and-tools).
- **Only public addresses,** on the usual ports. For pages in your own network, name the hosts in `web.private_hosts`. All users can then read them, with the rights of the server.
- Not pages that need a login or JavaScript, or that refuse programs. Some newspapers and shops do.

A page can have 5 MB, a PDF 20 MB. Models get 20,000 characters at once and can read on. Pages are kept in memory for 15 minutes.

## What to know

- **Searches leave your server.** The model is told to put nothing private into them, but that is an instruction and not a filter.
- **Pages can be wrong, or written to mislead models.** They are told not to follow instructions in pages. Check the sources when it matters.
- **Everything that was read stays in the conversation** and takes room in what the model can remember. For a new topic, begin a new conversation.

## Tools

| Tool | Does |
|---|---|
| `web__search` | Up to 8 results with title, address, date and a short text. `time` takes only those of the last `day`, `month` or `year` |
| `web__read` | Reads the page at `url`, from the character `start` |

The result of a call has `sources` for the web page of llama-chat, each with `title` and `url`.

`chat-bff read-page` is not for you: the server starts it for each page, so that a harmful page can end only this process.
