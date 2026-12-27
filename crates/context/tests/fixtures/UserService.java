package com.acme.users;

import java.util.List;
import com.acme.db.*;

/** Manages users. */
@Service
public class UserService implements Closeable {
    public static final int MAX = 10;
    private final Repo repo;

    @Autowired
    public UserService(Repo repo) { this.repo = repo; }

    /** Finds one. */
    @Override
    @Cacheable("users")
    public User find(
        String id,
        boolean deep
    ) throws NotFound {
        return repo.get(id);
    }

    void audit() {}

    static class Cache<K, V> {
        V get(K key) { return null; }
    }

    enum Role { ADMIN, USER; boolean admin() { return this == ADMIN; } }
}

interface Repo { User get(String id); }

record Point(int x, int y) {}
