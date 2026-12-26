import Edition from './Edition';
import Icon from './Icon';

export default function Brand() {
    return (
        <span className="brand">
            <Icon shape="brand" />
            <b>Breakwater</b>
            <Edition />
        </span>
    );
}
