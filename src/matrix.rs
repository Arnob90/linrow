#[allow(unused_imports)]
use crate::def_matrix;
#[allow(unused_imports)]
use crate::operation_logger::NoopLogger;
use crate::operation_logger::{InvertMatrixLogger, MatrixLogger};
use crate::row::DotProductError;
use crate::row::{Row, bilinear_dot_product};
use crate::traits::Scalar;
use crate::{impl_forward_ref_binop, impl_forward_ref_binop_scalar};
use num_traits::{One, Zero};
use rayon::prelude::*;
use std::fmt::{Debug, Display};
use std::ops::{Add, Index, IndexMut, Mul, Sub};
use thiserror::Error;

/// Represents a mathematical matrix.
///
/// A `Matrix` is composed of a vector of `Row`s, where each `Row` contains
/// a vector of values of type `T` representing the elements of the matrix.
///
/// # Examples
///
/// ```
/// use linrow::matrix::Matrix;
///
/// let matrix_data = vec![
///     vec![1.0, 2.0, 3.0],
///     vec![4.0, 5.0, 6.0],
/// ];
/// let matrix = Matrix::new(matrix_data).unwrap();
/// ```
#[derive(Clone, PartialEq)]
pub struct Matrix<T = f64> {
    rows: Vec<Row<T>>,
}

impl<T: Debug> Debug for Matrix<T> {
    /// Formats the matrix for display.
    ///
    /// Each row is displayed on a single line, and rows are separated by commas.
    /// The entire matrix is enclosed in square brackets.
    ///
    /// # Examples
    ///
    /// ```
    /// use linrow::matrix::Matrix;
    ///
    /// let matrix_data = vec![
    ///     vec![1.0, 2.0],
    ///     vec![3.0, 4.0],
    /// ];
    /// let matrix = Matrix::new(matrix_data).unwrap();
    /// assert_eq!(format!("{}", matrix), "[[1,2],[3,4]]");
    /// ```
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[")?;
        for (i, row) in self.rows.iter().enumerate() {
            if i > 0 {
                write!(f, ",")?;
            }
            write!(f, "{:?}", row)?; // This calls Row's Display directly
        }
        write!(f, "]")
    }
}

impl<T> Display for Matrix<T>
where
    T: Display,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut total = "[".to_string();
        for row in &self.rows {
            let row_str = row.to_string();
            let req: &str = &row_str[1..row_str.len() - 1];
            let req_with_line = req.to_owned() + "\n";
            total += &req_with_line;
        }
        if !self.rows.is_empty() {
            total.remove(total.len() - 1);
        }
        total += "]";
        write!(f, "{total}")
    }
}

#[derive(Debug, Error)]
pub enum MatrixCreationError {
    /// Returned when the input `Vec<Vec<T>>` has rows of inconsistent lengths.
    #[error("All columns must be of the same size")]
    InvalidDimensionError,
    /// Returned when the input `Vec<Vec<T>>` is empty, but its first row is also empty.
    #[error("Wtf is this empty matrix?")]
    EmptyMatrixError,
}

/// Internal enum used to track the result of moving a pivot during row operations.
enum PivotMoving {
    /// Indicates that a pivot was successfully moved to the specified `row` and `col`.
    PivotMoved { row: usize, col: usize },
    /// Indicates that the Row Echelon Form (REF) has been achieved and no more pivots can be found.
    REFAchieved,
}

impl<T> Index<usize> for Matrix<T> {
    type Output = Row<T>;
    /// Allows immutable access to a specific row of the matrix using array-like indexing.
    ///
    /// # Arguments
    ///
    /// * `index` - The zero-based index of the row to access.
    ///
    fn index(&self, index: usize) -> &Self::Output {
        &self.rows[index]
    }
}

impl<T> IndexMut<usize> for Matrix<T> {
    /// Allows mutable access to a specific row of the matrix using array-like indexing.
    ///
    /// # Arguments
    ///
    /// * `index` - The zero-based index of the row to access mutably.
    ///
    /// # Examples
    ///
    /// ```
    /// use linrow::matrix::Matrix;
    /// use linrow::row::Row;
    ///
    /// let matrix_data = vec![
    ///     vec![1.0, 2.0],
    ///     vec![3.0, 4.0],
    /// ];
    /// let mut matrix = Matrix::new(matrix_data).unwrap();
    /// matrix[0] = Row::new(vec![5.0, 6.0]);
    /// // assert_eq!(matrix[0], Row::new(vec![5.0, 6.0]));
    /// ```
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.rows[index]
    }
}

#[derive(Debug, Error)]
pub enum MatrixInversionError {
    #[error("Nonsquare matrix can't be inverted")]
    NonsquareMatrix,
}

impl<T> Matrix<T> {
    /// Creates a new `Matrix` from a `Vec<Vec<T>>`.
    ///
    /// The input `given_raw_matrix` is a vector of vectors, where each inner vector
    /// represents a row of the matrix. All inner vectors must have the same length
    /// to form a valid matrix.
    ///
    /// # Arguments
    ///
    /// * `given_raw_matrix` - A `Vec<Vec<T>>` representing the initial state of the matrix.
    ///
    /// # Returns
    ///
    /// A `Result` which is:
    /// - `Ok(Matrix)` if the matrix is successfully created.
    /// - `Err(MatrixCreationError::InvalidDimensionError)` if rows have inconsistent lengths.
    /// - `Err(MatrixCreationError::EmptyMatrixError)` if the matrix is empty (no rows or no columns).
    ///
    /// # Examples
    ///
    /// ```
    /// use linrow::matrix::{Matrix, MatrixCreationError};
    ///
    /// // Valid matrix
    /// let m1 = Matrix::new(vec![
    ///     vec![1.0, 2.0],
    ///     vec![3.0, 4.0],
    /// ]).unwrap();
    ///
    /// // Invalid: inconsistent row lengths
    /// let m2 = Matrix::new(vec![
    ///     vec![1.0, 2.0],
    ///     vec![3.0],
    /// ]);
    /// assert!(matches!(m2, Err(MatrixCreationError::InvalidDimensionError)));
    ///
    /// // Invalid: empty matrix (no columns)
    /// let m3:Result<Matrix<f64>,MatrixCreationError> = Matrix::new(vec![
    ///     vec![],
    ///     vec![],
    /// ]);
    /// assert!(matches!(m3, Err(MatrixCreationError::EmptyMatrixError)));
    ///
    /// // Valid: empty matrix (no rows)
    /// let m4: Matrix<f64> = Matrix::new(vec![]).unwrap();
    /// assert_eq!(m4.get_dimensions(), (0, 0));
    /// ```
    pub fn new(given_raw_matrix: Vec<Vec<T>>) -> Result<Self, MatrixCreationError> {
        if given_raw_matrix.is_empty() {
            return Ok(Matrix { rows: vec![] });
        }
        let first_row_len = given_raw_matrix.first().unwrap().len();
        for row in &given_raw_matrix {
            if row.len() != first_row_len {
                return Err(MatrixCreationError::InvalidDimensionError);
            }
        }
        if first_row_len == 0 {
            return Err(MatrixCreationError::EmptyMatrixError);
        }
        Ok(Matrix {
            rows: given_raw_matrix
                .into_iter()
                .map(|row| Row { row_elems: row })
                .collect(),
        })
    }

    pub fn from_rows(given_rows: Vec<Row<T>>) -> Result<Self, MatrixCreationError> {
        Self::new(given_rows.into_iter().map(|row| row.row_elems).collect())
    }

    fn raw_swap_rows(&mut self, i: usize, j: usize) {
        self.rows.swap(i, j);
    }

    /// Returns the dimensions of the matrix as a tuple `(rows, columns)`.
    ///
    /// If the matrix is empty (contains no rows), it returns `(0, 0)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use linrow::matrix::Matrix;
    ///
    /// let m1 = Matrix::new(vec![
    ///     vec![1.0, 2.0, 3.0],
    ///     vec![4.0, 5.0, 6.0],
    /// ]).unwrap();
    /// assert_eq!(m1.get_dimensions(), (2, 3));
    ///
    /// let m2: Matrix<f64> = Matrix::new(vec![]).unwrap();
    /// assert_eq!(m2.get_dimensions(), (0, 0));
    /// ```
    pub fn get_dimensions(&self) -> (usize, usize) {
        if self.rows.is_empty() {
            return (0, 0);
        }
        (self.rows.len(), self.rows.first().unwrap().row_elems.len())
    }
}

impl<T: Zero + Clone> Matrix<T> {
    pub fn with_dimensions(
        rows_num: usize,
        cols_num: usize,
    ) -> Result<Matrix<T>, MatrixCreationError> {
        Matrix::new(vec![vec![T::zero(); cols_num]; rows_num])
    }
}

impl<T: Zero + One + Clone> Matrix<T> {
    pub fn identity_matrix(dimension: usize) -> Result<Matrix<T>, MatrixCreationError> {
        let mut required_matrix = Self::with_dimensions(dimension, dimension)?;
        for i in 0..dimension {
            required_matrix[i][i] = T::one();
        }
        Ok(required_matrix)
    }

    /// Swaps two rows in the matrix.
    ///
    /// # Arguments
    ///
    /// * `i` - The index of the first row.
    /// * `j` - The index of the second row.
    ///
    /// # Panics
    ///
    /// Panics if `i` or `j` are out of bounds.
    ///
    /// # Examples
    ///
    /// ```
    /// use linrow::matrix::Matrix;
    /// use linrow::row::Row;
    /// use linrow::operation_logger::NoopLogger;
    ///
    /// let mut m = Matrix::new(vec![
    ///     vec![1.0, 2.0],
    ///     vec![3.0, 4.0],
    /// ]).unwrap();
    /// m.swap_rows(0, 1, &mut NoopLogger {});
    /// // assert_eq!(m[0], Row::new(vec![3.0, 4.0]));
    /// // assert_eq!(m[1], Row::new(vec![1.0, 2.0]));
    /// ```
    pub fn swap_rows<LoggerT: MatrixLogger<T>>(
        &mut self,
        i: usize,
        j: usize,
        logger: &mut LoggerT,
    ) {
        self.raw_swap_rows(i, j);
        let (rows_num, _) = self.get_dimensions();
        let mut required_matrix = Self::identity_matrix(rows_num).unwrap();
        required_matrix.raw_swap_rows(i, j);
        logger.log(required_matrix);
    }
}

impl<T: Scalar> Matrix<T> {
    /// Finds the first non-zero element (pivot) in or below `row_to_start`
    /// and moves its row to `row_to_start` by swapping.
    ///
    /// This is a crucial step in Gaussian elimination to find a pivot for a column.
    ///
    /// # Arguments
    ///
    /// * `row_to_start` - The row index from which to start searching for a pivot.
    ///
    /// # Returns
    ///
    /// A `PivotMoving` enum indicating whether a pivot was found and moved,
    /// or if the matrix is already in Row Echelon Form (REF) from this point onwards.
    fn move_first_pivot<LoggerT: MatrixLogger<T>>(
        &mut self,
        row_to_start: usize,
        matrix_logger: &mut LoggerT,
    ) -> PivotMoving {
        let (rows_len, columns_len) = self.get_dimensions();
        for col_idx in 0..columns_len {
            for row_idx in row_to_start..rows_len {
                if self[row_idx][col_idx].is_pivot() {
                    self.swap_rows(row_idx, row_to_start, matrix_logger);
                    return PivotMoving::PivotMoved {
                        row: row_to_start,
                        col: col_idx,
                    };
                }
            }
        }
        PivotMoving::REFAchieved
    }

    /// Reduces the rows below the given pivot row by performing row operations
    /// to make the elements below the pivot zero.
    ///
    /// This function assumes that the pivot element at `(pivot_row_idx, pivot_col_idx)`
    /// is non-zero. It first normalizes the pivot row (makes the pivot element 1)
    /// and then uses it to eliminate elements in the same column in subsequent rows.
    ///
    /// # Arguments
    ///
    /// * `(pivot_row_idx, pivot_col_idx)` - A tuple indicating the row and column
    ///   of the current pivot element.
    fn reduce_bottom_rows<LoggerT: MatrixLogger<T>>(
        &mut self,
        (pivot_row_idx, pivot_col_idx): (usize, usize),
        logger: &mut LoggerT,
    ) {
        let (row_len, _) = self.get_dimensions();
        let pivot_val = self[pivot_row_idx][pivot_col_idx].clone();
        let mut scale_matrix = Self::identity_matrix(row_len).unwrap();
        scale_matrix[pivot_row_idx][pivot_row_idx] = T::one() / (pivot_val.clone());
        self[pivot_row_idx] /= &pivot_val;
        logger.log(scale_matrix);
        let mut elimination_matrix = Self::identity_matrix(row_len).unwrap();
        for row_idx in pivot_row_idx + 1..row_len {
            let factor = self[row_idx][pivot_col_idx].clone();
            if factor.is_pivot() {
                let scaled_pivot_row = self[pivot_row_idx].clone() * &factor;
                self[row_idx] -= &scaled_pivot_row;
                elimination_matrix[row_idx][pivot_row_idx] = -factor;
            }
        }
        logger.log(elimination_matrix);
    }

    /// Converts the matrix into Row Echelon Form (REF) using Gaussian elimination.
    ///
    /// This method modifies the matrix in-place.
    ///
    /// The algorithm proceeds as follows:
    /// 1. Iterates through rows, finding the first non-zero element (pivot) in the current column.
    /// 2. Swaps the row containing the pivot with the current row if necessary.
    /// 3. Divides the pivot row by the pivot element to make the pivot 1.
    /// 4. Eliminates all elements below the pivot in the current column by subtracting
    ///    multiples of the pivot row from the rows below it.
    /// 5. Moves to the next row and column, repeating the process.
    ///
    /// # Returns
    ///
    /// A `Vec` of `(usize, usize)` tuples, where each tuple represents the `(row, column)`
    /// index of a pivot element in the resulting REF matrix.
    ///
    /// # Examples
    ///
    /// ```
    /// use linrow::matrix::Matrix;
    /// use linrow::operation_logger::NoopLogger;
    ///
    /// let mut m = Matrix::new(vec![
    ///     vec![1.0, 2.0, -1.0, -4.0],
    ///     vec![2.0, 3.0, -1.0, -11.0],
    ///     vec![-2.0, 0.0, -3.0, 22.0],
    /// ]).unwrap();
    ///
    /// m.row_echelon(&mut NoopLogger {});
    ///
    /// // The exact values might vary slightly due to floating point arithmetic,
    /// // but the form should be echelon.
    /// // Example expected form (not exact values):
    /// // [[1, 2, -1, -4],
    /// //  [0, 1, -1, -3],
    /// //  [0, 0, 1, -4]]
    /// ```
    pub fn row_echelon<LoggerT: MatrixLogger<T>>(
        &mut self,
        logger: &mut LoggerT,
    ) -> Vec<(usize, usize)> {
        let mut current_pivot_row: usize = 0;
        let mut pivot_locations: Vec<(usize, usize)> = vec![];
        loop {
            let move_first_pivot = self.move_first_pivot(current_pivot_row, logger);
            match move_first_pivot {
                PivotMoving::PivotMoved { row, col } => {
                    self.reduce_bottom_rows((row, col), logger);
                    current_pivot_row += 1;
                    pivot_locations.push((row, col));
                }
                PivotMoving::REFAchieved => {
                    return pivot_locations;
                }
            }
        }
    }

    /// Converts the matrix into Reduced Row Echelon Form (RREF) using Gauss-Jordan elimination.
    ///
    /// This method modifies the matrix in-place. It first calls `row_echelon` to get
    /// the matrix into Row Echelon Form, and then proceeds to eliminate elements
    /// above the pivots.
    ///
    /// The algorithm extends `row_echelon` by:
    /// 1. Identifying all pivot positions from the REF matrix.
    /// 2. For each pivot, starting from the last pivot and moving upwards,
    ///    it eliminates all elements above the pivot in its column by subtracting
    ///    multiples of the pivot row from the rows above it.
    ///
    /// # Examples
    ///
    /// ```
    /// use linrow::matrix::Matrix;
    /// use linrow::operation_logger::NoopLogger;
    /// let mut m = Matrix::new(vec![
    ///     vec![1.0, 2.0, 3.0, 9.0],
    ///     vec![2.0, -1.0, 1.0, 8.0],
    ///     vec![3.0, 0.0, -1.0, 3.0],
    /// ]).unwrap();
    ///
    /// m.reduced_row_echelon(&mut NoopLogger {});
    ///
    /// // Expected RREF for a unique solution:
    /// // [[1, 0, 0, 2],
    /// //  [0, 1, 0, -1],
    /// //  [0, 0, 1, 3]]
    /// ```
    pub fn reduced_row_echelon<LoggerT: MatrixLogger<T>>(&mut self, logger: &mut LoggerT) {
        let pivots = self.row_echelon(logger);
        let (rows_num, _) = self.get_dimensions();

        for (pivot_row_idx, pivot_col_idx) in pivots.into_iter().rev() {
            for to_check_row in (0..pivot_row_idx).rev() {
                let item_in_col = self[to_check_row][pivot_col_idx].clone();
                if item_in_col.is_pivot() {
                    let scale = self[pivot_row_idx].clone() * &item_in_col;
                    self[to_check_row] -= &scale;
                    let mut step_matrix = Self::identity_matrix(rows_num).unwrap();
                    step_matrix[to_check_row][pivot_row_idx] = -item_in_col;
                    logger.log(step_matrix);
                }
            }
        }
    }
}

impl<T> Matrix<T>
where
    T: Scalar,
{
    pub fn invert(&mut self) -> Result<(), MatrixInversionError> {
        let (rows_len, cols_len) = self.get_dimensions();
        if rows_len != cols_len {
            return Err(MatrixInversionError::NonsquareMatrix);
        }
        let mut invert_logger = InvertMatrixLogger::with_dimensions(self.get_dimensions().0);
        self.reduced_row_echelon(&mut invert_logger);
        *self = invert_logger.inverse_matrix();
        Ok(())
    }
}

impl<T> Mul<&Row<T>> for &Matrix<T>
where
    T: Scalar,
{
    type Output = Row<T>;
    /// Performs matrix-vector multiplication.
    ///
    /// Multiplies this `Matrix` by a `Row` (interpreted as a column vector).
    /// The number of columns in the matrix must equal the number of elements in the row.
    ///
    /// # Arguments
    ///
    /// * `rhs` - The `Row` to multiply the matrix by.
    ///
    /// # Returns
    ///
    /// A new `Row` representing the result of the multiplication.
    ///
    /// # Panics
    ///
    /// Panics if the number of columns in the matrix does not match the number of
    /// elements in the `rhs` row.
    ///
    /// # Examples
    ///
    /// ```
    /// use linrow::matrix::Matrix;
    /// use linrow::row::Row;
    ///
    /// let m = Matrix::new(vec![
    ///     vec![1.0, 2.0, 3.0],
    ///     vec![4.0, 5.0, 6.0],
    /// ]).unwrap();
    ///
    /// let v = Row::new(vec![7.0, 8.0, 9.0]);
    /// let result = m * v;
    /// assert_eq!(result, Row::new(vec![50.0, 122.0]));
    /// ```
    fn mul(self, rhs: &Row<T>) -> Self::Output {
        let (rows_len, _) = self.get_dimensions();
        let mut row: Row<T> = Row::new(vec![]);
        for i in 0..rows_len {
            row.row_elems
                .push(bilinear_dot_product(&self[i], rhs).expect(
                    "The column of given matrix is not equal to the dimension of the given vector",
                ));
        }
        row
    }
}
impl_forward_ref_binop!(Mul, mul, Matrix<T>, Row<T>, Row<T> where T:Scalar);

pub fn row_to_col_matrix<T: Clone>(given_column_matrix: &Matrix<T>) -> Matrix<T> {
    if given_column_matrix.rows.is_empty() {
        return Matrix { rows: vec![] };
    }
    // We guarantee that matrices are nonempty
    let number_of_cols = given_column_matrix[0].row_elems.len();
    let number_of_rows = given_column_matrix.rows.len();
    let mut result_rows: Vec<Vec<T>> = Vec::with_capacity(number_of_cols);
    for i in 0..number_of_cols {
        let mut row = Vec::with_capacity(number_of_rows);
        for j in 0..number_of_rows {
            row.push(given_column_matrix[j][i].clone());
        }
        result_rows.push(row);
    }
    Matrix::new(result_rows).unwrap()
}

impl<T> Matrix<T> {
    pub fn multiply(
        lhs: &Matrix<T>,
        rhs: &Matrix<T>,
        dot_product_func: impl Fn(&Row<T>, &Row<T>) -> Result<T, DotProductError> + Send + Sync,
    ) -> Matrix<T>
    where
        T: Clone + Send + Sync + Scalar,
    {
        let (_, lhs_col_len) = lhs.get_dimensions();
        let (rhs_row_len, _) = rhs.get_dimensions();
        assert_eq!(
            rhs_row_len, lhs_col_len,
            "Row number of RHS must match col number of LHS"
        );
        let col_matrix = row_to_col_matrix(rhs);

        let result_rows: Vec<Vec<T>> = lhs
            .rows
            .par_iter()
            .map(|row| {
                col_matrix
                    .rows
                    .iter()
                    .map(|col| dot_product_func(row, col).unwrap())
                    .collect()
            })
            .collect();
        Matrix::new(result_rows).unwrap()
    }
}

impl<T> Mul<&Matrix<T>> for &Matrix<T>
where
    T: Scalar,
{
    type Output = Matrix<T>;
    fn mul(self, rhs: &Matrix<T>) -> Self::Output {
        Matrix::multiply(self, rhs, bilinear_dot_product)
    }
}
impl_forward_ref_binop!(Mul, mul, Matrix<T>, Matrix<T>, Matrix<T> where T:Scalar);

impl<T: Scalar> From<Row<T>> for Matrix<T> {
    fn from(value: Row<T>) -> Self {
        let mut rows = vec![];
        for item in value {
            rows.push(Row::new(vec![item]));
        }
        Matrix::from_rows(rows).unwrap()
    }
}
impl<T: Scalar> Mul<&T> for &Matrix<T>
where
    T: Scalar,
{
    type Output = Matrix<T>;

    fn mul(self, rhs: &T) -> Self::Output {
        let req_rows: Vec<_> = self.rows.iter().map(|r| r * rhs).collect();
        Matrix::from_rows(req_rows).unwrap()
    }
}

impl_forward_ref_binop_scalar!(
    Mul, mul, Matrix<T>, T, Matrix<T>
    where T:Scalar
);

impl<T: Scalar> std::ops::Sub<&Matrix<T>> for &Matrix<T> {
    type Output = Matrix<T>;

    fn sub(self, rhs: &Matrix<T>) -> Self::Output {
        assert_eq!(
            self.get_dimensions(),
            rhs.get_dimensions(),
            "Matrix dimension mismatch during subtraction"
        );

        let res_rows = self
            .rows
            .iter()
            .zip(&rhs.rows)
            .map(|(r1, r2)| r1 - r2) // Single pass, 1 allocation, native subtraction
            .collect();

        Matrix::from_rows(res_rows).unwrap()
    }
}

impl_forward_ref_binop_scalar!(
    Sub, sub, Matrix<T>, Matrix<T>, Matrix<T>
    where T:Scalar
);
pub fn conjugate_matrix<T: Scalar>(matrix: &mut Matrix<T>) {
    for row in &mut matrix.rows {
        for elem in &mut row.row_elems {
            *elem = elem.conj();
        }
    }
}

impl<T> Add<&Matrix<T>> for &Matrix<T>
where
    T: Scalar,
{
    type Output = Matrix<T>;
    fn add(self, rhs: &Matrix<T>) -> Self::Output {
        let lhs_dims = self.get_dimensions();
        let rhs_dims = rhs.get_dimensions();
        assert_eq!(lhs_dims, rhs_dims);
        let mut req: Matrix<T> = Matrix::with_dimensions(lhs_dims.0, lhs_dims.1).unwrap();
        let res_rows: Vec<Row<T>> = self
            .rows
            .iter()
            .zip(&rhs.rows)
            .map(|(r1, r2)| r1 + r2)
            .collect();
        req.rows = res_rows;
        req
    }
}
impl_forward_ref_binop!(Add,add,Matrix<T>,Matrix<T>,Matrix<T> where T:Scalar);

#[cfg(test)]
mod tests {
    use crate::operation_logger::NoopLogger;

    use super::*; // Import your Matrix, Row, and EPSILON

    // Helper macro to compare two f64 values within EPSILON
    #[test]
    fn test_rref_unique_solution() {
        // System:
        // 1x + 2y + 3z = 9
        // 2x - 1y + 1z = 8
        // 3x + 0y - 1z = 3
        // Solution: x=2, y=-1, z=3
        let mut m = def_matrix![
            [1.0, 2.0, 3.0, 9.0],
            [2.0, -1.0, 1.0, 8.0],
            [3.0, 0.0, -1.0, 3.0],
        ]
        .unwrap();

        m.reduced_row_echelon(&mut NoopLogger {});

        let expected = def_matrix![
            [1.0, 0.0, 0.0, 2.0],
            [0.0, 1.0, 0.0, -1.0],
            [0.0, 0.0, 1.0, 3.0],
        ]
        .unwrap();

        assert_eq!(m, expected);
    }
    #[test]
    fn test_rref_sympy_example() {
        let mut m = def_matrix![
            [1.0, 2.0, 0.0, 5.0, 0.0, -3.0],
            [-1.0, -2.0, 1.0, -6.0, 1.0, 2.0],
            [-2.0, -4.0, 0.0, -10.0, 1.0, 8.0],
        ]
        .unwrap();

        m.reduced_row_echelon(&mut NoopLogger {});

        let expected = def_matrix![
            [1.0, 2.0, 0.0, 5.0, 0.0, -3.0],
            [0.0, 0.0, 1.0, -1.0, 0.0, -3.0],
            [0.0, 0.0, 0.0, 0.0, 1.0, 2.0],
        ]
        .unwrap();

        assert_eq!(m, expected);
    }

    #[test]
    fn test_rref_dependent_rows() {
        // Row 2 is exactly 2x Row 1. Row 3 is 3x Row 1.
        let mut m = def_matrix![[1.0, 2.0, 3.0], [2.0, 4.0, 6.0], [3.0, 6.0, 9.0],].unwrap();

        m.reduced_row_echelon(&mut NoopLogger {});

        let expected = def_matrix![[1.0, 2.0, 3.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0],].unwrap();

        assert_eq!(m, expected);
    }

    #[test]
    fn test_rref_inconsistent_system() {
        let mut m = def_matrix![[1.0, 1.0, 5.0], [1.0, 1.0, 10.0],].unwrap();

        m.reduced_row_echelon(&mut NoopLogger {});

        // The bottom row will evaluate to 0 = 1
        let expected = def_matrix![
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 1.0], // 0x + 0y = 1
        ]
        .unwrap();

        assert_eq!(m, expected);
    }

    #[test]
    fn test_rref_requires_row_swap() {
        let mut m = def_matrix![
            [0.0, 2.0, 4.0], // Cannot use 0.0 as pivot!
            [1.0, 1.0, 3.0],
        ]
        .unwrap();
        m.reduced_row_echelon(&mut NoopLogger {});

        let expected = def_matrix![[1.0, 0.0, 1.0], [0.0, 1.0, 2.0],].unwrap();

        assert_eq!(m, expected);
    }

    #[test]
    fn test_rref_identity_matrix() {
        let mut m = def_matrix![[1.0, 0.0], [0.0, 1.0],].unwrap();

        m.reduced_row_echelon(&mut NoopLogger {});

        let expected = def_matrix![[1.0, 0.0], [0.0, 1.0],].unwrap();

        assert_eq!(m, expected);
    }
    #[test]
    fn test_matrix_vector_multiplication() {
        let m = def_matrix![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0],].unwrap();

        let v = vec![7.0, 8.0, 9.0];
        let row = Row { row_elems: v };
        let result = m * row;

        let expected = vec![
            1.0 * 7.0 + 2.0 * 8.0 + 3.0 * 9.0, // 50.0
            4.0 * 7.0 + 5.0 * 8.0 + 6.0 * 9.0, // 122.0
        ];
        let expected_row = Row {
            row_elems: expected,
        };

        assert_eq!(result, expected_row);
    }

    #[test]
    fn test_matrix_matrix_multiplication_square() {
        let m1 = def_matrix![[1.0, 2.0], [3.0, 4.0],].unwrap();

        let m2 = def_matrix![[5.0, 6.0], [7.0, 8.0],].unwrap();

        let result = m1 * m2;

        let expected = def_matrix![
            [
                1.0 * 5.0 + 2.0 * 7.0, // 19.0
                1.0 * 6.0 + 2.0 * 8.0, // 22.0
            ],
            [
                3.0 * 5.0 + 4.0 * 7.0, // 43.0
                3.0 * 6.0 + 4.0 * 8.0, // 50.0
            ],
        ]
        .unwrap();

        assert_eq!(result, expected);
    }

    #[test]
    fn test_matrix_matrix_multiplication_rectangular() {
        // 2x3 Matrix
        let m1 = def_matrix![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0],].unwrap();

        // 3x2 Matrix
        let m2 = def_matrix![[7.0, 8.0], [9.0, 10.0], [11.0, 12.0],].unwrap();

        let result = m1 * m2;

        // Result should be 2x2
        let expected = def_matrix![
            [
                1.0 * 7.0 + 2.0 * 9.0 + 3.0 * 11.0,  // 58.0
                1.0 * 8.0 + 2.0 * 10.0 + 3.0 * 12.0, // 64.0
            ],
            [
                4.0 * 7.0 + 5.0 * 9.0 + 6.0 * 11.0,  // 139.0
                4.0 * 8.0 + 5.0 * 10.0 + 6.0 * 12.0, // 154.0
            ],
        ]
        .unwrap();

        assert_eq!(result, expected);
    }

    #[test]
    fn test_matrix_multiplication_identity() {
        let m = def_matrix![[1.0, 2.0], [3.0, 4.0],].unwrap();

        let identity = def_matrix![[1.0, 0.0], [0.0, 1.0],].unwrap();

        let result = m.clone() * identity;

        // A * I = A
        assert_eq!(result, m);
    }

    #[test]
    fn test_inverse() {
        let m = def_matrix![[1.0, 2.0], [3.0, 4.0],].unwrap();

        // Keep a copy of the original to multiply later
        let mut m_inverse = m.clone();
        m_inverse.invert().unwrap();

        // An invertible matrix multiplied by its inverse must equal the identity matrix
        let result = m * m_inverse;
        let identity = def_matrix![[1.0, 0.0], [0.0, 1.0],].unwrap();

        assert_eq!(result, identity);
    }
    #[test]
    fn debug_empty_matrix() {
        let matrix = Matrix::<f64>::new(vec![]).unwrap();

        assert_eq!(format!("{:?}", matrix), "[]");
    }

    #[test]
    fn debug_single_row_matrix() {
        let matrix = Matrix::new(vec![vec![1.0, 2.0, 3.0]]).unwrap();

        assert_eq!(format!("{:?}", matrix), "[[1.0, 2.0, 3.0]]");
    }

    #[test]
    fn debug_multiple_rows() {
        let matrix = Matrix::new(vec![vec![1.0, 2.0], vec![3.0, 4.0]]).unwrap();

        assert_eq!(format!("{:?}", matrix), "[[1.0, 2.0],[3.0, 4.0]]");
    }

    #[test]
    fn display_empty_matrix() {
        let matrix = Matrix::<f64>::new(vec![]).unwrap();

        assert_eq!(format!("{}", matrix), "[]");
    }

    #[test]
    fn display_single_row() {
        let matrix = Matrix::new(vec![vec![1.0, 2.0, 3.0]]).unwrap();

        assert_eq!(format!("{}", matrix), "[1.0 2.0 3.0]");
    }

    #[test]
    fn display_multiple_rows() {
        let matrix = Matrix::new(vec![vec![1.0, 2.0], vec![3.0, 4.0], vec![5.0, 6.0]]).unwrap();

        assert_eq!(format!("{}", matrix), "[1.0 2.0\n3.0 4.0\n5.0 6.0]");
    }

    #[test]
    fn debug_and_display_are_different() {
        let matrix = Matrix::new(vec![vec![1, 2], vec![3, 4]]).unwrap();

        assert_eq!(format!("{:?}", matrix), "[[1, 2],[3, 4]]");

        assert_eq!(format!("{}", matrix), "[1 2\n3 4]");
    }
}
