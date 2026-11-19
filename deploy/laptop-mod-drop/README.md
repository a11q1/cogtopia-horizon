# Cogtopia — fichiers de test sur le portable

## `neoforge-1.21.1/`

Les 44 JAR conservés après le tri des mods similaires. Ils servent de références
et aux tests Java NeoForge 1.21.1. **Ne pas les copier directement dans le dossier
`mods` d'une instance Horizon native** : Horizon ne charge pas les JAR NeoForge
comme du code Rust.

Going Nuclear et Power Grid sont bien présents dans cette sélection. Leurs ports
Horizon natifs ne sont pas encore disponibles ; les JAR permettent de préparer
et comparer l'instance Java de référence.

## `horizon-native/`

Le code source épinglé de Create for Horizon 0.9.0. Sur ce portable, le client
natif est déjà compilé et installé dans l'instance **Cogtopia Rust Lab** sous la
version `native-9f42064-47a3e6fedded` ; il n'est donc pas nécessaire de recopier
les JAR NeoForge dans cette instance.

Serveur Create de test : `proxmox.tailc83032.ts.net:25567`

Serveur Earth sans mods : `proxmox.tailc83032.ts.net:25566`

Les fichiers `horizon-mod-selection.*` documentent les choix et les doublons
retirés.
