import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import { coinTone, contrast, lighten, original, palette, textOn } from '../../resources/js/colours';
import Settings from '../../resources/js/pages/Settings';

vi.mock('@inertiajs/react', () => ({ Link: 'a', router: {} }));

/** Every shade from black to white, in steps coarse enough to be quick. */
const steps = ['00', '33', '66', '99', 'cc', 'ff'];
const everything = steps.flatMap((r) => steps.flatMap((g) => steps.map((b) => `#${r}${g}${b}`)));

describe('colours', () => {
    it('stay readable whatever someone picks', () => {
        for (const colour of [...everything, ...Object.values(original)]) {
            expect(contrast(textOn(colour), colour), colour).toBeGreaterThanOrEqual(4.5);
            for (const surface of ['#081a26', '#0f2a3b', '#17384b', '#1c3247']) {
                expect(contrast(lighten(colour), surface), `${colour} on ${surface}`).toBeGreaterThanOrEqual(4.5);
            }
        }
    });

    it('are only lightened when they need it', () => {
        expect(lighten('#ffd34d')).toBe('#ffd34d');
        expect(lighten('#000000')).not.toBe('#000000');
    });

    it('start with the original ones and take on what was chosen', () => {
        expect(palette()).toMatchObject({ '--main': original.main, '--bitcoin': original.bitcoin });
        expect(palette({ ...original, bitcoin: '#ffcc00' })).toMatchObject({
            '--main': original.main,
            '--bitcoin': '#ffcc00',
            '--on-bitcoin': '#000000',
        });
    });

    it('are shared by coins without one of their own', () => {
        expect(coinTone('USD')).toEqual(coinTone('GBP'));
        expect(coinTone('SOL')).toEqual(coinTone('DOT'));
        expect(coinTone('SOL')).not.toEqual(coinTone('XBT'));
    });
});

describe('settings page', () => {
    it('has a colour picker for each thing, filled with what is used now', () => {
        const page = renderToStaticMarkup(<Settings colours={{ ...original, ethereum: '#123456' }} />);
        expect(page.match(/type="color"/g)).toHaveLength(6);
        for (const label of ['Buttons', 'Assistant and markers', 'Cash', 'Bitcoin', 'Ethereum', 'Other coins']) {
            expect(page).toContain(label);
        }
        expect(page).toContain('value="#123456"');
        expect(page).toContain('Use the original colours');
    });

    it('has nothing to save or undo at first', () => {
        const page = renderToStaticMarkup(<Settings colours={null} />);
        expect(page).toMatch(/<button class="button" disabled="">Saved<\/button>/);
        expect(page).not.toContain('Use the original colours');
    });
});
