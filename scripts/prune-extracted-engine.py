import argparse
import hashlib
import json
import shutil
import tomllib
from pathlib import Path


def digest(path):
	return hashlib.sha256(path.read_bytes().replace(b'\r\n', b'\n')).hexdigest()


def main():
	parser = argparse.ArgumentParser(description='Safely remove obsolete engine crate copies from ComposeCraft after migration.')
	parser.add_argument('--composecraft', type=Path, required=True)
	parser.add_argument('--apply', action='store_true')
	args = parser.parse_args()
	root = args.composecraft.resolve()
	engine = Path(__file__).resolve().parent.parent
	baseline = json.loads((engine / 'scripts/extraction-baseline.json').read_text(encoding='utf-8'))
	manifest = (root / 'Cargo.toml').read_text(encoding='utf-8')
	dirs = sorted({'/'.join(Path(path).parts[:2]) for path in baseline})
	if root == engine or any(f'"{directory}"' in manifest for directory in dirs):
		raise SystemExit('Refusing cleanup: install the consumer manifest first; engine crates must not be workspace members.')
	if any(not (engine / directory / 'Cargo.toml').is_file() for directory in dirs):
		raise SystemExit('Refusing cleanup: independent engine checkout is incomplete.')
	deps = tomllib.loads(manifest)['workspace']['dependencies']
	for name in ('composition-core', 'composition-engine', 'composecraft-runtime'):
		value = deps.get(name, {})
		if not isinstance(value, dict) or not ('git' in value or ('path' in value and (root / value['path']).resolve() == engine / 'crates' / name)):
			raise SystemExit(f'Refusing cleanup: {name} is not connected to the independent engine.')
	problems = []
	present = []
	for directory in dirs:
		folder = root / directory
		if not folder.exists():
			continue
		if folder.is_symlink() or not folder.is_dir() or folder.resolve() != folder:
			problems.append(f'Unexpected directory: {folder}')
			continue
		present.append(folder)
		for path in folder.rglob('*'):
			if path.is_symlink():
				problems.append(f'Symlink: {path}')
			elif path.is_file():
				relative = path.relative_to(root).as_posix()
				if relative not in baseline or digest(path) != baseline[relative]:
					problems.append(f'Unknown or changed file: {relative}')
	if problems:
		raise SystemExit('Refusing all cleanup:\n' + '\n'.join(problems))
	for folder in present:
		print(f'{"Removing" if args.apply else "Would remove"}: {folder}')
		if args.apply:
			shutil.rmtree(folder)
	print(f'{len(present)} verified directories; {"removed" if args.apply else "dry run only"}.')
	return


if __name__ == '__main__':
	main()
