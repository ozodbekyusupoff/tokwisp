/** False shows a notice above the header: the install commands and the repository are not public yet. */
export const RELEASED: boolean = true;
export const REPO = 'https://github.com/ozodbekyusupoff/tokwisp';
export const SITE = 'https://tokwisp.web.app';
export const AUTHOR = { name: 'Ozodbek Sobirjonovich', url: 'https://ozodbeksobirjonovich.uz' };
export const DESCRIPTION =
  'TokWisp reduces unnecessary AI context, compresses repetitive tool output, and helps you understand where every token goes. Local, free and open source under MIT.';
export const INSTALL = {
  unix: 'curl -fsSL https://tokwisp.web.app/install.sh | sh',
  windows: 'irm https://tokwisp.web.app/install.ps1 | iex',
  npm: 'npx -y github:ozodbekyusupoff/tokwisp init',
};
export const NAV = [
  ['Features', '/#features'],
  ['How it works', '/#how'],
  ['Benchmarks', '/#benchmarks'],
  ['Documentation', '/docs'],
] as const;
