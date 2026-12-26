# Roadmap

What is coming in Kubri, roughly in order. Plans change with what people report, so [tell us](https://github.com/snaketech-tu/kubri/issues/new?template=idea.yml) what you are missing. What has already shipped is in the [changelog](../CHANGELOG.md).

## Now: 2.0, a solid base

2.0 makes Kubri easier to trust and to install. Most of it has already shipped in 1.x: a build for Windows on Arm, checks of every dependency, a signed record of how each build was made, the Helm chart as an OCI package, and [docs for running Kubri for a team](TEAMS.md). What is left:

- **Signed apps.** The macOS app is signed and notarized, and the Windows installer is signed, so neither shows a warning on first start.
- **More ways to install.** An apt repository for Debian and Ubuntu, Homebrew, winget and the AUR.

## Next

Chosen after 2.0 from what people ask for most. Ideas we already have:

- Forms for common objects, so you can create and change them without YAML.
- Alerts when something in a cluster you watch goes wrong.
- Saved views: a list with its filter, columns and namespaces under a name.

## Later

- Kubri on Flathub.
- More integrations, chosen by request.

## Releases

A new minor version comes out when what is ready has been used on real clusters as a beta. There is no fixed schedule: sometimes that is a few days after the last one, sometimes a few weeks. A patch comes out when a bug should not wait. The desktop app can follow the [betas](RELEASING.md#betas) too.
