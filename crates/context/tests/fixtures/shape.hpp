#pragma once
#include <vector>

namespace geo {

/// A shape.
template <typename T>
class Shape : public Base {
public:
    explicit Shape(T size) : size_(size) {}
    virtual ~Shape() = default;
    virtual double area() const = 0;
    Shape& operator=(const Shape& other);

    class Iterator {
    public:
        bool next();
    };

private:
    void reset();
    T size_;
};

using Shapes = std::vector<int>;

enum class Kind { Round, Flat };

inline double total(const Shapes& all) { return 0; }

}  // namespace geo

void geo::Shape<int>::reset() {}
