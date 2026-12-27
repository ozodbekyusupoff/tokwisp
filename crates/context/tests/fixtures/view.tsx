import React from "react";

type Props = { title: string };

export default function View({ title }: Props) {
  const onClick = React.useCallback(() => {}, []);
  return <button onClick={onClick}>{title}</button>;
}

export const Card = React.memo(({ title }: Props) => <b>{title}</b>);
