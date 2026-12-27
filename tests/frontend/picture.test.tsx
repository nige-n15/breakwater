import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import { Canvas } from '../../resources/js/components/Picture';

vi.mock('@inertiajs/react', () => ({ Link: 'a', router: {}, useHttp: () => ({ processing: false }) }));

const picture = { title: 'The Teapot', prose: 'It rained.', prompt: 'A village', image: 'data:image/jpeg;base64,AA' };
const html = (more = {}) =>
    renderToStaticMarkup(<Canvas picture={picture} busy={false} problem={null} onPaint={vi.fn()} {...more} />);

describe('picture', () => {
    it('shows the picture with its words, and lets it be saved', () => {
        const page = html();
        expect(page).toContain('alt="A village"');
        expect(page).toContain('It rained.');
        expect(page).toContain('download="breakwater-picture.jpg"');
    });

    it('offers another go after a problem, but not while it is painting', () => {
        expect(html({ picture: null, problem: 'No luck' })).toContain('Try again');
        expect(html({ picture: null, busy: true })).not.toContain('<button');
    });
});
