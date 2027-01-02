# Login

Users are those of llama-lb. llama-chat has no accounts of its own: at the first login it makes an API key named `llama-chat` for the user in llama-lb, and uses that key from then on. The key is stored encrypted and never sent to the browser. The limits that llama-lb sets for a user apply here too.

Without `oidc` in the config, users log in with their password of llama-lb. With it, single sign-on is the only way in.

## Single sign-on with Rauthy

llama-chat and llama-lb must use the same provider, and llama-lb must be a version that has `oidc.token_clients`.

1. In the Rauthy admin UI, add a client:

   | Setting | Value |
   |---|---|
   | Client ID | `llama-chat` |
   | Confidential | yes |
   | Redirect URI | `https://chat.example.com/auth/callback` |
   | Flow | `authorization_code` |
   | PKCE challenge | `S256` |
   | Scopes, also as defaults | `openid`, `profile`, `email` |
   | ID token algorithm | `EdDSA` |

2. Let llama-lb accept its logins, and restart llama-lb:

   ```yaml
   oidc:
     token_clients: [llama-chat]
   ```

3. Configure llama-chat:

   ```yaml
   server:
     public_url: https://chat.example.com
   oidc:
     issuer: https://auth.example.com/auth/v1/   # as in llama-lb
     client_id: llama-chat
     client_secret: ${OIDC_CLIENT_SECRET}
   ```

Both servers must be able to reach the public address of Rauthy. Users need the role `llama-lb:admin` or `llama-lb:standard` there, as for llama-lb itself. A user who is new to llama-lb is added at the first login.

### The desktop app

Its window has no passkeys, so the [app](desktop.md) lets the browser of the user log in. It opens `/auth/oidc/login` there with a `challenge`, the SHA-256 of a secret that only the app knows, and the `port` where it listens on this computer. After the login, llama-chat sends the browser to `http://127.0.0.1:PORT` with a code, and gives the browser itself no session. The app changes the code and its secret into a session with `POST /auth/app`. A code works once and for one minute. The client in Rauthy stays as it is.

## Passwords

llama-lb blocks an address for 15 minutes after 5 failed logins. llama-chat passes the address of the client on, but llama-lb believes it only if the address of llama-chat is in its `server.trusted_proxies`. Otherwise all users of llama-chat share one limit.

## Good to know

- Admins of llama-lb are also admins here and can write [announcements](announcements.md). A changed role applies at the next login.
- The session cookie needs HTTPS. Only on `localhost`, most browsers also keep it without.
- Logging out of llama-chat does not log out of Rauthy.
- To block someone at once, disable the user in llama-lb. The key then stops working, and the next request to llama-lb ends the sessions here. Taking the role away in Rauthy only prevents new logins.
- A key that was deleted in llama-lb is replaced at the next login. One that was disabled is not: the login is refused until it is enabled again.
- If the database or `security.secret` is lost, users get new keys at the next login. With a lost database, the old keys stay in llama-lb until someone deletes them.
