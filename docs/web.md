# Web search

Models can search the web and read pages, if the operator has set up a search service. They do it on their own when an answer depends on something current or uncertain, or when the user gives an address. The chat shows what was searched, and every page as a link.

Users can switch it off for a conversation, with **web** in the menu **Tools**.

## Switching it on

There are two services. One is enough. With both, SearXNG is asked first, so that the free searches of Exa last longer. Exa is asked if SearXNG fails or finds nothing, or if only one of its search engines still answers.

**Both together work best.** Search engines soon refuse a server that asks a lot: in a test, about 60 searches within a few minutes were enough for DuckDuckGo and Google. They answer again after minutes or hours.

| | SearXNG | Exa |
|---|---|---|
| What it is | A program on your server that asks Google, DuckDuckGo and others | A company with a search engine of its own |
| Cost | None | Free up to a limit each month |
| Who sees the searches | The search engines, all from your server | Exa, together with your account |
| Weakness | Search engines refuse a server for a while when it asks a lot | Ends when the free credits are used up |

### SearXNG

It is a part of [`compose.yaml`](deployment.md). Add this to `.env`, and run `docker compose up -d`:

```sh
COMPOSE_PROFILES=web
SEARXNG_URL=http://searxng:8080
SEARXNG_SECRET=…        # openssl rand -hex 32
```

`searxng.yml` has to be next to `compose.yaml`. It takes the [settings of SearXNG](https://docs.searxng.org/admin/settings/). Its version is fixed in `compose.yaml`, and `SEARXNG_VERSION` in `.env` changes it. When searches get worse, a newer one often helps, because search engines change.

You can also set `SEARXNG_URL` to a SearXNG of your own. It has to give out JSON: `search.formats` in its `settings.yml` needs `json`.

### Exa

Make an account and a key at [dashboard.exa.ai](https://dashboard.exa.ai/api-keys), and add this to `.env`:

```sh
EXA_API_KEY=…
```

As of January 2027, the free plan has $10 of credits, which are filled up on the first day of each month. A search costs $0.007, so that is about 1,400 searches a month for the whole server. Without credits, Exa refuses searches, and the log says so. See its [prices](https://exa.ai/docs/admin/pricing.md) and what it does with [your data](https://exa.ai/privacy-policy).

### An installation from before version 0.9

Get `searxng.yml` from [`deploy`](../deploy), and take over from the new files there: the section `web` in `config.yaml`, and in `compose.yaml` the two variables, the service `searxng` and the network `search`, which `llama-chat` needs, too. An MCP server with the name `web` needs another one.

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
