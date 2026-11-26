import argparse
import json
import re
from pathlib import Path

CC_PACKAGES = ('composition-core', 'composition-engine', 'composition-node-api', 'composecraft-runtime', 'composition-node-registry', 'composition-node-ofx', 'composition-io-files', 'composecraft-ofx')
AC_PACKAGES = ('composition-core', 'composecraft-runtime')


def update_manifest(path, packages, url, rev):
	text = path.read_text(encoding='utf-8')
	start = text.index('[workspace.dependencies]')
	end_match = re.search(r'^\[', text[start + len('[workspace.dependencies]'):], re.M)
	end = start + len('[workspace.dependencies]') + end_match.start() if end_match else len(text)
	section = text[start:end]
	for name in packages:
		pattern = rf'(?m)^{re.escape(name)}[ \t]*=[ \t]*\{{[^\n]*\}}[ \t]*$'
		replacement = f'{name} = {{ git = {json.dumps(url)}, rev = {json.dumps(rev)} }}'
		section, count = re.subn(pattern, replacement, section)
		if count != 1:
			raise ValueError(f'{path}: expected exactly one workspace entry for {name}, found {count}')
	return text[:start] + section + text[end:]


def update_deny(path, url):
	text = path.read_text(encoding='utf-8')
	match = re.search(r'^allow-git\s*=\s*\[([^\n]*)\]', text, re.M)
	if not match:
		raise ValueError(f'{path}: expected existing allow-git list')
	values = json.loads('[' + match.group(1) + ']')
	for item in (url, 'https://github.com/iqch/craft-nurbs'):
		if item not in values:
			values.append(item)
	return text[:match.start()] + 'allow-git = ' + json.dumps(values) + text[match.end():]


def main():
	parser = argparse.ArgumentParser(description='Pin both applications to the same independent rendering library commit.')
	parser.add_argument('--composecraft', type=Path, required=True)
	parser.add_argument('--anicraft', type=Path, required=True)
	parser.add_argument('--git-url', required=True)
	parser.add_argument('--rev', required=True)
	parser.add_argument('--dry-run', action='store_true')
	args = parser.parse_args()
	if not re.fullmatch(r'[0-9a-fA-F]{40}', args.rev):
		parser.error('--rev must be a full 40-character Git commit SHA')
	if not re.fullmatch(r'https://[^\s"\\]+', args.git_url):
		parser.error('--git-url must be an HTTPS Git repository URL')
	cc, ac = args.composecraft.resolve(), args.anicraft.resolve()
	if cc == ac:
		parser.error('the two application roots must differ')
	paths = (cc / 'Cargo.toml', ac / 'Cargo.toml', ac / 'deny.toml')
	changes = (update_manifest(paths[0], CC_PACKAGES, args.git_url, args.rev.lower()), update_manifest(paths[1], AC_PACKAGES, args.git_url, args.rev.lower()), update_deny(paths[2], args.git_url))
	for path, content in zip(paths, changes):
		if not args.dry_run:
			path.write_text(content, encoding='utf-8')
		print(f'{"Would update" if args.dry_run else "Updated"}: {path}')
	print('Both applications must resolve Cargo.lock and be rebuilt. No Git operations performed.')
	return


if __name__ == '__main__':
	main()
