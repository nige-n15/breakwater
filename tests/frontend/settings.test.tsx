import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import { coinTone, contrast, darken, lighten, original, palette, textOn } from '../../resources/js/colours';
import Settings from '../../resources/js/pages/Settings';
import SignInCode from '../../resources/js/pages/SignInCode';
import TwoFactor, { type Props } from '../../resources/js/pages/TwoFactor';
import WhatsNew from '../../resources/js/pages/WhatsNew';

vi.mock('@inertiajs/react', () => ({
    Link: 'a',
    router: {},
    useForm: (data: object) => ({ data, errors: {}, processing: false }),
}));

/** Every shade from black to white, in steps coarse enough to be quick. */
const steps = ['00', '33', '66', '99', 'cc', 'ff'];
const everything = steps.flatMap((r) => steps.flatMap((g) => steps.map((b) => `#${r}${g}${b}`)));

describe('colours', () => {
    it('stay readable whatever someone picks', () => {
        for (const colour of [...everything, ...Object.values(original)]) {
            expect(contrast(textOn(colour), colour), colour).toBeGreaterThanOrEqual(4.5);
            for (const surface of ['#110e22', '#201b38', '#362c62']) {
                expect(contrast(lighten(colour), surface), `${colour} on ${surface}`).toBeGreaterThanOrEqual(4.5);
            }
            for (const surface of ['#ffffff', '#eef2f8', '#e5edff']) {
                expect(contrast(darken(colour), surface), `${colour} on ${surface}`).toBeGreaterThanOrEqual(4.5);
                expect(contrast(darken(colour, 3), surface), `${colour} on ${surface}`).toBeGreaterThanOrEqual(3);
            }
        }
    });

    it('are only changed when they need it', () => {
        expect(lighten('#ffd34d')).toBe('#ffd34d');
        expect(lighten('#000000')).not.toBe('#000000');
        expect(darken('#6a11cb')).toBe('#6a11cb');
        expect(darken('#ffffff')).not.toBe('#ffffff');
    });

    it('start with the original ones and take on what was chosen', () => {
        expect(palette()).toMatchObject({ '--main': original.main, '--bitcoin': original.bitcoin });
        expect(palette({ ...original, bitcoin: '#ffcc00' })).toMatchObject({
            '--main': original.main,
            '--bitcoin': '#ffcc00',
            '--on-bitcoin': '#000000',
        });
    });

    it('uses lavender controls on indigo and respects personal colours', () => {
        expect(palette()).toMatchObject({ '--main': '#3155b2', '--button-dark': '#bba8ff' });
        expect(palette({ ...original, main: '#441100' })).toMatchObject({
            '--button-dark': '#441100',
            '--button-text-dark': '#ffffff',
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

    it('starts by matching the device, and offers light and dark', () => {
        const page = renderToStaticMarkup(<Settings colours={null} />);
        const switched = page.slice(page.indexOf('Light or dark'), page.indexOf('Colours'));
        expect(switched.match(/aria-pressed="[a-z]+"/g)).toEqual([
            'aria-pressed="true"',
            'aria-pressed="false"',
            'aria-pressed="false"',
        ]);
        expect(switched.indexOf('Match this device')).toBeLessThan(switched.indexOf('Dark'));
    });

    it('has nothing to save or undo at first', () => {
        const page = renderToStaticMarkup(<Settings colours={null} />);
        expect(page).toMatch(/<button class="button" disabled="">(?:(?!<\/button>).)*Saved<\/button>/);
        expect(page).not.toContain('Use the original colours');
    });
});

describe('two-step sign-in', () => {
    const page = (more: Partial<Props>) =>
        renderToStaticMarkup(
            <TwoFactor colours={null} on={false} setup={null} codes={null} left={0} {...more} />,
        ).replaceAll('&#x27;', "'");

    it('shows one thing to do at a time', () => {
        expect(page({})).toContain('Set it up');
        expect(page({})).not.toMatch(/Turn it on|Turn it off/);

        const setup = page({
            setup: { key: 'ABCDEFGH', link: 'otpauth://totp/x', path: 'M0 0h1v1h-1z', size: 21 },
        });
        expect(setup).toContain('ABCD EFGH');
        expect(setup).toContain('href="otpauth://totp/x"');
        expect(setup).toContain('viewBox="-4 -4 29 29"');
        expect(setup).toContain('Turn it on');
        expect(setup).not.toContain('Set it up');

        const on = page({ on: true, left: 1 });
        expect(on).toContain('1 recovery code left.');
        expect(on).toContain('Turn it off');
        expect(on).not.toMatch(/Turn it on|Write these down/);
    });

    it('shows new recovery codes first', () => {
        const html = page({ on: true, left: 2, codes: ['ABCDE-FGHIJ', 'KLMNO-PQRST'] });
        expect(html).toContain('<li>ABCDE-FGHIJ</li>');
        expect(html.indexOf('Write these down now')).toBeLessThan(html.indexOf('Two-step sign-in is on'));
    });

    it('lets a phone fill in the code by itself', () => {
        const html = renderToStaticMarkup(<SignInCode />);
        expect(html).toContain('autoComplete="one-time-code"');
        expect(html).toContain('inputMode="numeric"');
    });
});

it('lists what is new', () => {
    const html = renderToStaticMarkup(
        <WhatsNew
            colours={null}
            releases={[
                {
                    version: '9.1.0',
                    day: '2020-06-01',
                    name: 'A name',
                    notes: '<ul><li>A change</li></ul>',
                },
            ]}
        />,
    );
    expect(html).toContain('A name</h2>');
    expect(html).toContain('1 June 2020');
    expect(html).toContain('<li>A change</li>');
});
