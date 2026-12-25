import { Link, router } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';

import { original, palette, tone, type Colours } from '../colours';
import { Coin } from '../components/Account';
import Edition from '../components/Edition';
import Icon from '../components/Icon';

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
        <div className="page" style={palette(colours)}>
            <div className="deep">
                <header className="wide top">
                    <b className="brand">Breakwater</b>
                    <Edition />
                    <Link className="plain back" href="/">
                        Back
                    </Link>
                </header>
                <div className="wide intro">
                    <h1>Settings</h1>
                </div>
            </div>
            <main className="wide appearance">
                <h2>Appearance</h2>
                <p>Only you see these colours. Green and red always mean up and down.</p>
                {problem && (
                    <p role="alert" className="problem">
                        Not saved. {problem}
                    </p>
                )}
                <div className="pickers">
                    {pickers.map(({ name, label, badge }) => (
                        <label key={name} className="card picker-card" style={tone(name)}>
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
                <button className="button" disabled={saving || !unsaved} onClick={save}>
                    {saving ? 'Saving…' : unsaved ? 'Save colours' : 'Saved'}
                </button>
                {!same(original) && (
                    <button className="plain keep" disabled={saving} onClick={() => setColours(original)}>
                        Use the original colours
                    </button>
                )}
            </main>
        </div>
    );
}
