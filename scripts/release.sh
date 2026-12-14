#!/usr/bin/env bash
# Sube la versión en todos los manifiestos, commitea y pushea el tag que
# dispara "Build Release Draft". Uso: bun run release 38.0.4
set -euo pipefail

version="${1:-}"
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
	echo "uso: bun run release <version mayor.menor.parche>" >&2
	exit 1
fi

if [[ -n "$(git status --porcelain)" ]]; then
	echo "hay cambios sin commitear: hacé commit o stash antes de releasear" >&2
	exit 1
fi

if git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then
	echo "el tag v$version ya existe" >&2
	exit 1
fi

sed -i -E "s/^([[:space:]]*\"version\": )\"[^\"]+\"/\1\"$version\"/" \
	package.json src-tauri/tauri.conf.json
sed -i -E "s/^(version = )\"[^\"]+\"/\1\"$version\"/" src-tauri/Cargo.toml
sed -i -E "s/^(  version = )\"[^\"]+\";/\1\"$version\";/" dist/nix/package.nix

for file in package.json src-tauri/Cargo.toml src-tauri/tauri.conf.json dist/nix/package.nix; do
	if ! grep -q "$version" "$file"; then
		echo "no se pudo actualizar la versión en $file" >&2
		exit 1
	fi
done

cargo update --workspace --offline
bun test --conditions=browser ./tests/frontend/ui/versionMetadata.test.mjs

git add package.json src-tauri/Cargo.toml src-tauri/tauri.conf.json dist/nix/package.nix Cargo.lock
git commit -m "chore(release): v$version"
git tag "v$version"
git push origin main
git push origin "v$version"

echo
echo "Tag v$version pusheado. Seguí el build de Windows con:"
echo "  gh run watch --repo devarchive17/prime --exit-status"
echo "Y cuando el tester lo apruebe, publicá el draft:"
echo "  gh workflow run publish-release.yml --repo devarchive17/prime -f tag=v$version -f publish=yes"
