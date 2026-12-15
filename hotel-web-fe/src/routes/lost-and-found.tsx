import { createFileRoute } from '@tanstack/react-router';
import { RouteById } from '../router/renderRouteFromRegistry';

export const Route = createFileRoute('/lost-and-found')({
  component: () => <RouteById id="lost-and-found" />,
});
