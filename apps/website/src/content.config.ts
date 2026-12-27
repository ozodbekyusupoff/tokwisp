import { defineCollection } from 'astro:content';
import { z } from 'astro/zod';
import { glob } from 'astro/loaders';

export const collections = {
  guide: defineCollection({
    loader: glob({ pattern: '**/*.md', base: '../../docs/guide' }),
    schema: z.object({ title: z.string(), description: z.string().default(''), order: z.number().default(999) }),
  }),
};
