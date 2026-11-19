# CT137 Horizon Earth test instance

- Server directory: `/srv/cogtopia-horizon-test`
- Runtime: `/opt/cogtopia-horizon/releases/nightly-2026-11-13`
- Minecraft: 26.3
- Test port: `25566`
- Public Crafty instance: untouched
- Pristine rollback world: `/srv/cogtopia-horizon-staging/earth24kdappledforests`

The `cogtopia-wrap` datapack wraps players east/west across X `-13312…13311`
and closes the map at Z `-7680…7679`. Vehicle/passenger behaviour must be
validated before production use.

Useful commands on CT137:

```sh
/opt/cogtopia-horizon/releases/nightly-2026-11-13/horizon-server --dir /srv/cogtopia-horizon-test status
/opt/cogtopia-horizon/releases/nightly-2026-11-13/horizon-server --dir /srv/cogtopia-horizon-test logs -n 100
/opt/cogtopia-horizon/releases/nightly-2026-11-13/horizon-server --dir /srv/cogtopia-horizon-test cmd datapack list
```

