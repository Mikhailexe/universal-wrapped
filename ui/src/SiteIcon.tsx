import { useState } from "react";

/**
 * A site's real favicon, with the coloured letter tile as the fallback.
 * The image is served by this app from its own database, so showing a page
 * never contacts the site.
 */
export function SiteIcon({
  host,
  name,
  color,
  hasIcon,
  size = 30,
}: {
  host: string;
  name: string;
  color: string;
  hasIcon?: boolean;
  size?: number;
}) {
  const [broken, setBroken] = useState(false);
  const radius = Math.max(6, Math.round(size * 0.3));
  if (!hasIcon || broken) {
    return (
      <span
        className="site-icon"
        style={{ background: color, width: size, height: size, borderRadius: radius, fontSize: Math.round(size * 0.47) }}
      >
        {(name.trim().charAt(0) || "?").toUpperCase()}
      </span>
    );
  }
  return (
    <img
      className="site-icon-img"
      src={`/api/site-icon?host=${encodeURIComponent(host)}`}
      alt=""
      title={host}
      width={size}
      height={size}
      style={{ width: size, height: size, borderRadius: radius }}
      onError={() => setBroken(true)}
    />
  );
}
