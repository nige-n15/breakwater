# Hosting on Coolify

One container runs everything: the site, the database file and the five-minute timer. There is no nginx, PHP, separate database or scheduler to set up. This hosts practice trading only.

1. Add the repository as an application with the **Dockerfile** build pack. Port **8080**, health check **/up**.
2. Mount a persistent volume at `/app/storage`. **It holds the database. Without it, every deploy erases the pots and the accounts.**
3. Keep it to **one** replica. The database is a single file.
4. Set these in Coolify, never in Git:

   | Variable | Value |
   | --- | --- |
   | `APP_KEY` | Output of `cargo run -- key:generate --show`, run on your own computer |
   | `APP_URL` | The public `https://` address |
   | `PILOT_CAPITAL` | Pounds in each new practice pot. Default `200` |
   | `PILOT_POTS` | `size:drop limit` in percent. Default `25:35,55:50` |
   | `FUND_MAX_LOSS` | Percent all pots together may lose before everything is sold. Default `22` |
   | `PILOT_FEE_BPS` | Kraken's fee in hundredths of a percent. Default `80` |

   Changing the pot settings never alters pots that already exist.
5. Deploy. Database changes are applied on every start. The first build compiles the framework, so it is the slow one.
6. Add people in the Coolify terminal. This is the only way to create accounts. New people are read-only unless you say otherwise.

   ```sh
   breakwater user:add you@example.com --full-access
   breakwater user:add friend@example.com
   ```

7. Sign in and choose **Start the practice run**.

| Command | What it does |
| --- | --- |
| `breakwater pilot:start` / `pilot:pause` | Allow or pause buying |
| `breakwater pilot:unlock 55` | Let the 55% pot buy again after its drop limit |
| `breakwater fund:restart` | Let the fund buy again after its floor. The floor then counts from the lower value |
| `breakwater user:add someone@example.com` | Also resets that person's password and signs them out |

Do not add a Kraken key. Nothing reads one yet. See `docs/roadmap.md`.
