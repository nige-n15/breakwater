import type { Colours } from '../colours';
import Icon from '../components/Icon';
import SubPage from '../components/SubPage';
import { date } from '../format';

export interface Release {
    version: string;
    day: string;
    name: string;
    /** HTML the server makes from CHANGELOG.md. */
    notes: string;
}

export default function WhatsNew({ colours, releases }: { colours: Colours | null; releases: Release[] }) {
    return (
        <SubPage colours={colours} icon="news" title="What's new">
            {releases.map(({ version, day, name, notes }) => (
                <article key={version} className="panel release">
                    <header>
                        <h2>
                            <Icon shape="tag" />
                            {name}
                        </h2>
                        <p className="note">
                            <time dateTime={day}>{date(Date.parse(day) / 1000)}</time>, version {version}
                        </p>
                    </header>
                    <div dangerouslySetInnerHTML={{ __html: notes }} />
                </article>
            ))}
        </SubPage>
    );
}
