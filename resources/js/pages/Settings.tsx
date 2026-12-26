import { router } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';

import { original, tone, type Colours } from '../colours';
import { Coin } from '../components/Account';
import Icon, { type Shape } from '../components/Icon';
import Problem from '../components/Problem';
import SettingsPage from '../components/SettingsPage';
import { chosenTheme, chooseTheme, type Theme } from '../theme';

const themes: { theme: Theme | null; name: string; icon: Shape }[] = [
    { theme: null, name: 'Match this device', icon: 'device' },
    { theme: 'light', name: 'Light', icon: 'light' },
    { theme: 'dark', name: 'Dark', icon: 'dark' },
];

const pickers: { name: keyof Colours; label: string; badge: ReactNode }[] = [
    { name: 'main', label: 'Buttons', badge: <Badge shape="press" /> },
    { name: 'accent', label: 'Assistant and markers', badge: <Badge shape="talk" /> },
    { name: 'cash', label: 'Cash', badge: <Coin code="GBP" /> },
    { name: 'bitcoin', label: 'Bitcoin', badge: <Coin code="XBT" /> },
    { name: 'ethereum', label: 'Ethereum', badge: <Coin code="ETH" /> },
    { name: 'other', label: 'Other coins', badge: <Badge shape="coins" /> },
];

function Badge({ shape }: { shape: 'press' | 'talk' | 'coins' }) {
    return (
        <span className="badge" aria-hidden="true">
            <Icon shape={shape} />
        </span>
    );
}

/** Takes effect at once. Nothing is sent to the server. */
function LightOrDark() {
    const [chosen, setChosen] = useState(chosenTheme);

    return (
        <section className="panel" aria-labelledby="theme">
            <h2 id="theme">
                <Icon shape="evening" />
                Light or dark
            </h2>
            <div className="switch themes" role="group" aria-labelledby="theme">
                {themes.map(({ theme, name, icon }) => (
                    <button
                        key={name}
                        aria-pressed={theme === chosen}
                        onClick={() => {
                            chooseTheme(theme);
                            setChosen(theme);
                        }}
                    >
                        <Icon shape={icon} />
                        {name}
                    </button>
                ))}
            </div>
        </section>
    );
}

export default function Settings({ colours: saved }: { colours: Colours | null }) {
    const [colours, setColours] = useState<Colours>({ ...original, ...saved });
    const [saving, setSaving] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const same = (other: Colours) => pickers.every(({ name }) => colours[name] === other[name]);
    const unsaved = !same({ ...original, ...saved });

    const save = () =>
        router.put('/settings/appearance', colours, {
            preserveScroll: true,
            onStart: () => {
                setSaving(true);
                setProblem(null);
            },
            onFinish: () => setSaving(false),
            onError: (errors) => setProblem(Object.values(errors)[0]),
        });

    return (
        <SettingsPage colours={colours} current="/settings/appearance">
            {problem && (
                <div className="bare notice">
                    <Problem>Not saved. {problem}</Problem>
                </div>
            )}
            <LightOrDark />
            <header className="panel">
                <h2>
                    <Icon shape="palette" />
                    Colours
                </h2>
                <p className="note">Only you see these. Green and red always mean up and down.</p>
            </header>
            <div className="pickers">
                {pickers.map(({ name, label, badge }) => (
                    <label key={name} className="panel" style={tone(name)}>
                        <span className="what">
                            {badge}
                            {label}
                        </span>
                        <span className="swatch">
                            <input
                                type="color"
                                value={colours[name]}
                                onChange={(event) => setColours({ ...colours, [name]: event.target.value })}
                            />
                            <span aria-hidden="true">Change</span>
                        </span>
                    </label>
                ))}
            </div>
            <div className="panel actions">
                <button className="button" disabled={saving || !unsaved} onClick={save}>
                    <Icon shape="save" />
                    {saving ? 'Saving…' : unsaved ? 'Save colours' : 'Saved'}
                </button>
                {!same(original) && (
                    <button className="plain" disabled={saving} onClick={() => setColours(original)}>
                        <Icon shape="undo" />
                        Use the original colours
                    </button>
                )}
            </div>
        </SettingsPage>
    );
}
