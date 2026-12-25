import { palette } from '../colours';
import Icon, { type Shape } from '../components/Icon';

interface Props {
    error: { status: number; message: string };
}

const words: Record<number, [Shape, string]> = {
    403: ['locked', 'Your account can look but not make changes.'],
    404: ['lost', "That page doesn't exist."],
    503: ['repair', 'Breakwater is being updated. Try again in a minute.'],
};

export default function ErrorPage({ error }: Props) {
    const [icon, text] = words[error.status] ?? ['trouble', 'Something went wrong. Try again in a minute.'];

    return (
        <main className="page door" style={palette()}>
            <div className="panel">
                <h1>
                    <Icon shape={icon} />
                    {text}
                </h1>
                <p>
                    <a className="plain" href="/">
                        <Icon shape="back" />
                        Back to your pots
                    </a>
                </p>
            </div>
        </main>
    );
}
