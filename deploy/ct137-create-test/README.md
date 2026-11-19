# CT137 Earth + Create for Horizon lab

- Server directory: `/srv/cogtopia-horizon-create-test`
- Native engine: `/opt/cogtopia-horizon/build/create-server/horizon-engine`
- Horizon: `nightly-2026-11-13-9f42064`
- Create for Horizon: `0.9.0` (`b99cab50ffdccdcc827e54d547b39c81a53efe11`)
- Minecraft: `26.3`
- Test port: `25567`
- World: disposable Earth copy `earth24k-create-lab`

This lab is a copy of the Earth baseline on `25566`, separate from both that
source and the public Crafty Java server on `25565`. It is for Create gameplay,
world-wrap and restart testing; it must not be used as the production world.
The older disposable world `create-lab` is retained as rollback material.

`horizon-mods.txt` enables the Create content bundled into the native engine.
The original Create JAR is not installed on the server; it is an optional,
local client-side source for the original models and textures.

Useful commands on CT137:

```sh
/opt/cogtopia-horizon/build/create-server/horizon-server --dir /srv/cogtopia-horizon-create-test status
/opt/cogtopia-horizon/build/create-server/horizon-server --dir /srv/cogtopia-horizon-create-test logs -n 100
/opt/cogtopia-horizon/build/create-server/horizon-server --dir /srv/cogtopia-horizon-create-test cmd list
```
