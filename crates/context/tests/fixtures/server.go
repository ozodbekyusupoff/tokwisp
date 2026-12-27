package server

import (
	"context"
	log "github.com/acme/app/pkg/log"
)

// MaxConns limits clients.
const MaxConns = 100

const (
	StateIdle = iota
	stateBusy
)

type (
	Handler func(ctx context.Context) error
	ID      string
)

// Server serves.
type Server[T any] struct {
	addr string
	log  *log.Logger
	data map[string]T
	other map[string]map[string]string
}

type Store interface {
	Get(key string) (string, error)
}

// Handle answers one request.
func (s *Server[T]) Handle(
	ctx context.Context,
	id ID,
) error {
	return nil
}

func New[T any](addr string) *Server[T] { return nil }

func helper() {}
