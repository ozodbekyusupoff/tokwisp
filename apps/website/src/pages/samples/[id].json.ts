import data from '../../data/samples.json';
import type { Samples } from '../../lib/types.ts';
const { samples } = data as unknown as Samples;
export const getStaticPaths = () => samples.map((s) => ({ params: { id: s.id }, props: { s } }));
export const GET = ({ props }: { props: { s: unknown } }) => new Response(JSON.stringify(props.s));
